use std::{
    path::Path,
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

use engine_project::sections::InputAxis;
use engine_scene::{ComponentRegistry, ObjectId, Scene};
use serde_json::Value;

use crate::{
    ScriptClass,
    compiler::{BuildResult, ScriptProject, SourceFile},
    input::{GameInput, InputState},
    managed,
    native::{self, enter, take_text},
    runtime::{FrameInfo, Runtime},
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

/// Compiles and runs the scripts of a project. There is one .NET per process, so
/// only one game can run at a time.
#[derive(Default)]
pub struct Scripting {
    project: Option<OpenProject>,
    status: ScriptStatus,
    classes: Vec<ScriptClass>,
    runtime: Option<Runtime>,
    is_running: bool,
    pub input: GameInput,
}

struct OpenProject {
    files: ScriptProject,
    registry: Arc<ComponentRegistry>,
    /// The files that were compiled last.
    compiled: Vec<SourceFile>,
    build: Option<Receiver<Result<BuildResult, String>>>,
    checked_at: Option<Instant>,
}

impl Scripting {
    /// Starts to compile the scripts of a project. `registry` contains the
    /// components that scripts can use.
    pub fn open_project(&mut self, root: &Path, registry: &Arc<ComponentRegistry>) {
        self.classes.clear();
        self.status = ScriptStatus::Empty;
        self.project = Some(OpenProject {
            files: ScriptProject::new(root),
            registry: registry.clone(),
            compiled: Vec::new(),
            build: None,
            checked_at: None,
        });
        self.compile_changes();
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
        if sources == project.compiled {
            return;
        }
        let has_sources = !sources.is_empty();
        project.compiled = sources;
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
        if let Err(error) = project.files.write_files(&project.registry) {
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
            // Input from before the start does not count.
            self.input = GameInput::default();
        }
    }

    /// Starts new scripts and calls FixedUpdate as often as needed, then Update.
    pub fn update(
        &mut self,
        scene: &mut Scene,
        frame: &Frame,
        fixed_steps: u32,
        axes: &[InputAxis],
    ) {
        let input = self.input.take();
        native::set_input(axes, input.held);
        self.run(scene, |runtime| {
            runtime.begin_frame(&frame_info(frame, input));
            for _ in 0..fixed_steps {
                runtime.fixed_update();
            }
            runtime.update();
        });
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
    fn run(&self, scene: &mut Scene, call: impl FnOnce(Runtime)) {
        if let Some(runtime) = self.runtime.filter(|_| self.is_running) {
            enter(scene, || call(runtime));
        }
    }
}

fn frame_info(frame: &Frame, input: InputState) -> FrameInfo {
    FrameInfo {
        time: frame.time,
        delta: frame.delta as f32,
        unscaled_delta: frame.unscaled_delta as f32,
        fixed_delta: frame.fixed_delta as f32,
        padding: 0.0,
        input,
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
