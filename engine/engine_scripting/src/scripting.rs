use std::{
    collections::BTreeMap,
    path::Path,
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

use engine_animation::{AnimationOutput, ScriptDefaults};
use engine_input::{ActionAsset, InputSystem};
use engine_physics::{CollisionMessage, Messages};
use engine_project::sections::InputAxis;
use engine_scene::{
    ComponentRegistry, ObjectId, Scene, engine_assets::AssetLibrary, ui::events::UiMessage,
};
use serde_json::{Value, json};

use crate::{
    ScriptClass,
    compiler::{BuildResult, ScriptProject, SourceFile},
    input_class::InputAsset,
    managed,
    native::{self, enter, take_text},
    runtime::{FrameInfo, Runtime, length},
};

/// How often the files are checked for changes.
const CHECK_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScriptStatus {
    /// There are no scripts, or no project.
    #[default]
    Empty,
    Compiling,
    /// The scripts have errors or cannot be compiled at all.
    Failed,
    Ready,
}

/// One step of the running game.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// Seconds since the game started, including this frame.
    pub time: f64,
    pub delta: f64,
    /// Without the time scale.
    pub unscaled_delta: f64,
    pub fixed_delta: f64,
}

/// Who made the game, for the place of its files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Application {
    pub company: String,
    pub product: String,
}

/// Compiles and runs the scripts of a project. There is one .NET per process, so
/// only one game can run at a time.
#[derive(Default)]
pub struct Scripting {
    project: Option<OpenProject>,
    status: ScriptStatus,
    classes: Vec<ScriptClass>,
    runtime: Option<Runtime>,
    is_running: bool,
    /// What the player does. Works without scripts, too.
    pub input: InputSystem,
}

struct OpenProject {
    files: ScriptProject,
    registry: Arc<ComponentRegistry>,
    /// The files that were compiled last.
    compiled: Vec<SourceFile>,
    /// The files with input actions, and whether they were changed since they were compiled.
    input_actions: Vec<InputAsset>,
    has_new_input_actions: bool,
    build: Option<Receiver<Result<BuildResult, String>>>,
    checked_at: Option<Instant>,
}

impl Scripting {
    /// Uses the scripts of a project. They are compiled by [`compile_changes`](
    /// Self::compile_changes) and [`poll`](Self::poll). `registry` contains the components
    /// that scripts can use.
    pub fn open_project(&mut self, root: &Path, registry: &Arc<ComponentRegistry>) {
        self.classes.clear();
        self.status = ScriptStatus::Empty;
        self.project = Some(OpenProject {
            files: ScriptProject::new(root),
            registry: registry.clone(),
            compiled: Vec::new(),
            input_actions: Vec::new(),
            has_new_input_actions: false,
            build: None,
            checked_at: None,
        });
    }

    pub fn status(&self) -> ScriptStatus {
        self.status
    }

    /// The scripts that can be added to objects.
    pub fn classes(&self) -> &[ScriptClass] {
        &self.classes
    }

    pub fn class(&self, name: &str) -> Option<&ScriptClass> {
        self.classes.iter().find(|class| class.name == name)
    }

    /// The classes that receive messages from physics.
    pub fn listeners(&self) -> BTreeMap<String, Messages> {
        self.classes
            .iter()
            .filter(|class| class.messages() != Messages::NONE)
            .map(|class| (class.name.clone(), class.messages()))
            .collect()
    }

    /// Sets the names of the layers, in the order of their numbers.
    pub fn set_layers(&mut self, names: &[String]) {
        native::set_layers(names);
    }

    /// Sets the names that decide where the game keeps its files.
    pub fn set_application(&mut self, application: &Application) {
        native::set_application(application);
    }

    /// Sets the input actions for which classes are generated.
    pub fn set_input_actions(&mut self, assets: Vec<InputAsset>) {
        if let Some(project) = &mut self.project
            && project.input_actions != assets
        {
            project.input_actions = assets;
            project.has_new_input_actions = true;
        }
    }

    pub fn is_running(&self) -> bool {
        self.is_running
    }

    /// Compiles changed scripts and loads them when they are ready, but not while
    /// the game is running. Call regularly.
    pub fn poll(&mut self, now: Instant) {
        self.finish_build();
        let is_due = self.project.as_ref().is_some_and(|project| {
            project
                .checked_at
                .is_none_or(|time| now.duration_since(time) >= CHECK_INTERVAL)
        });
        if is_due {
            if let Some(project) = &mut self.project {
                project.checked_at = Some(now);
            }
            self.compile_changes();
        }
    }

    /// Starts to compile if scripts have changed since the last time.
    pub fn compile_changes(&mut self) {
        let Some(project) = &mut self.project else {
            return;
        };
        if self.is_running || project.build.is_some() {
            return;
        }
        let sources = project.files.sources();
        if sources == project.compiled && !project.has_new_input_actions {
            return;
        }
        let has_sources = !sources.is_empty();
        project.compiled = sources;
        project.has_new_input_actions = false;
        if !has_sources {
            self.classes.clear();
            self.status = ScriptStatus::Empty;
            return;
        }
        if managed::FILES.is_empty() {
            self.status = ScriptStatus::Failed;
            log::error!(
                "scripts cannot be used: the engine was built without the .NET SDK. \
                 Install it and build the engine again."
            );
            return;
        }
        if let Err(error) = project
            .files
            .write_files(&project.registry, &project.input_actions)
        {
            self.status = ScriptStatus::Failed;
            log::error!("could not write the C# project: {error}");
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let files = project.files.clone();
        thread::spawn(move || {
            // Fails only if the project was closed in the meantime.
            let _ = sender.send(files.build());
        });
        project.build = Some(receiver);
        self.status = ScriptStatus::Compiling;
    }

    fn finish_build(&mut self) {
        let Some(project) = &mut self.project else {
            return;
        };
        let result = match project.build.as_ref().map(Receiver::try_recv) {
            None | Some(Err(TryRecvError::Empty)) => return,
            Some(Ok(result)) => result,
            Some(Err(TryRecvError::Disconnected)) => Err("the compiler has stopped".to_owned()),
        };
        project.build = None;
        self.status = ScriptStatus::Failed;
        match result {
            Err(error) => log::error!("could not compile the scripts: {error}"),
            Ok(result) => {
                for message in &result.messages {
                    let level = if message.is_error {
                        log::Level::Error
                    } else {
                        log::Level::Warn
                    };
                    log::log!(target: "script", level, "{}", message.text);
                }
                if result.success && self.load() {
                    self.status = ScriptStatus::Ready;
                    log::info!("compiled the scripts");
                }
            }
        }
    }

    /// Loads the compiled scripts, which also resets their static fields.
    fn load(&mut self) -> bool {
        let Some(project) = &self.project else {
            return false;
        };
        let runtime = match Runtime::get(&project.files.engine_folder()) {
            Ok(runtime) => runtime,
            Err(error) => {
                log::error!("scripts cannot be used: {error}");
                return false;
            }
        };
        self.runtime = Some(runtime);
        if !runtime.load(&project.files.assembly().to_string_lossy()) {
            return false;
        }
        match serde_json::from_str::<Vec<ScriptClass>>(&take_text()) {
            Ok(mut classes) => {
                classes.sort_by(|a, b| a.name.cmp(&b.name));
                self.classes = classes;
                true
            }
            Err(error) => {
                log::error!("could not read the description of the scripts: {error}");
                false
            }
        }
    }

    // Running

    /// Does nothing if there are no scripts that can run.
    pub fn start(&mut self, time_scale: f64) {
        if self.status == ScriptStatus::Ready
            && self.load()
            && let Some(runtime) = self.runtime
        {
            runtime.start_game(time_scale as f32);
            self.is_running = true;
        }
    }

    /// Starts new scripts and tells them about input. Every frame begins with this, after
    /// [`InputSystem::update`].
    pub fn begin_frame(
        &mut self,
        scene: &mut Scene,
        frame: &Frame,
        axes: &[InputAxis],
        ui_messages: &[UiMessage],
    ) {
        native::set_axes(axes);
        let info = frame_info(frame, &self.input, ui_messages);
        self.run(scene, |runtime| runtime.begin_frame(&info));
    }

    /// Calls FixedUpdate, before a step of physics.
    pub fn fixed_update(&mut self, scene: &mut Scene) {
        self.run(scene, Runtime::fixed_update);
    }

    /// Calls OnCollisionEnter and similar methods, all in one call of C#.
    pub fn send_collisions(&mut self, scene: &mut Scene, messages: &[CollisionMessage]) {
        if !messages.is_empty() {
            self.run(scene, |runtime| runtime.send_collisions(messages));
        }
    }

    pub fn update(&mut self, scene: &mut Scene) {
        self.run(scene, Runtime::update);
    }

    /// Changes the fields of scripts that were animated, and calls the methods for events of
    /// clips.
    pub fn send_animations(&mut self, scene: &mut Scene, output: &AnimationOutput) {
        for value in &output.values {
            let (class, field) = (&value.class, &value.field);
            self.set_value(scene, value.object, class, field, Some(value.value.clone()));
        }
        if output.events.is_empty() {
            return;
        }
        let events = output.events.iter().map(|message| {
            json!({
                "object": message.object,
                "function": message.event.function,
                "time": message.event.time,
                "number": message.event.number,
                "integer": message.event.integer,
                "text": message.event.text,
            })
        });
        let events = Value::Array(events.collect()).to_string();
        self.run(scene, |runtime| runtime.send_animation_events(&events));
    }

    /// The values that the fields of all scripts have in the code.
    pub fn defaults(&self) -> ScriptDefaults {
        let classes = self.classes.iter().map(|class| {
            let fields = class.fields.iter();
            let fields = fields.map(|field| (field.name.clone(), field.default.clone()));
            (class.name.clone(), fields.collect())
        });
        ScriptDefaults(classes.collect())
    }

    /// Calls LateUpdate and removes destroyed objects.
    pub fn late_update(&mut self, scene: &mut Scene) {
        self.run(scene, Runtime::late_update);
    }

    pub fn stop(&mut self, scene: &mut Scene) {
        self.run(scene, Runtime::stop_game);
        self.is_running = false;
    }

    /// Copies the current values of the scripts of an object to the scene, for the
    /// Inspector.
    pub fn save_values(&mut self, scene: &mut Scene, id: ObjectId) {
        if !scene.scripts(id).is_empty() {
            self.run(scene, |runtime| runtime.save_values(id.raw()));
        }
    }

    /// Changes a field in the scene, and in the game if it is running. `None` goes
    /// back to the value in the code, which has no effect on a running game.
    pub fn set_value(
        &mut self,
        scene: &mut Scene,
        id: ObjectId,
        class: &str,
        field: &str,
        value: Option<Value>,
    ) {
        if let Some(value) = &value {
            let json = value.to_string();
            self.run(scene, |runtime| {
                runtime.set_value(id.raw(), class, field, &json);
            });
        }
        scene.edit_script(id, class, |script| match value {
            Some(value) => {
                script.values.insert(field.to_owned(), value);
            }
            None => {
                script.values.remove(field);
            }
        });
    }

    pub fn set_enabled(&mut self, scene: &mut Scene, id: ObjectId, class: &str, enabled: bool) {
        scene.edit_script(id, class, |script| script.enabled = enabled);
        self.run(scene, |runtime| {
            runtime.set_enabled(id.raw(), class, enabled);
        });
    }

    /// Calls C# if the game is running.
    fn run(&mut self, scene: &mut Scene, call: impl FnOnce(Runtime)) {
        if let Some(runtime) = self.runtime.filter(|_| self.is_running) {
            enter(scene, &mut self.input, || call(runtime));
        }
    }
}

/// The files with input actions that can be read. Reports the others.
pub fn read_input_actions(assets: &AssetLibrary) -> Vec<InputAsset> {
    let files = assets.all_input_actions().into_iter();
    files
        .filter_map(|file| match ActionAsset::parse(&file.text) {
            Ok(asset) => Some((file.id, file.name.clone(), asset)),
            Err(error) => {
                log::error!("could not read {}: {error}", file.path.display());
                None
            }
        })
        .collect()
}

fn frame_info(frame: &Frame, input: &InputSystem, ui_messages: &[UiMessage]) -> FrameInfo {
    FrameInfo {
        time: frame.time,
        delta: frame.delta as f32,
        unscaled_delta: frame.unscaled_delta as f32,
        fixed_delta: frame.fixed_delta as f32,
        padding: 0.0,
        input: *input.state(),
        actions: input.actions().as_ptr(),
        action_events: input.events().as_ptr(),
        ui_messages: ui_messages.as_ptr(),
        action_count: length(input.actions().len()),
        action_event_count: length(input.events().len()),
        ui_message_count: length(ui_messages.len()),
        end_padding: 0,
    }
}

/// The content of a new script. The class is named after the file, without the
/// characters that a class name cannot have.
pub fn script_template(file_name: &str) -> String {
    let mut class: String = file_name
        .chars()
        .filter(|letter| letter.is_alphanumeric() || *letter == '_')
        .collect();
    if class
        .chars()
        .next()
        .is_none_or(|first| first.is_ascii_digit())
    {
        class.insert(0, '_');
    }
    format!(
        "using Engine;

public class {class} : MonoBehaviour
{{
    // Called once before the first Update
    void Start()
    {{
    }}

    // Called once per frame
    void Update()
    {{
    }}
}}
"
    )
}
