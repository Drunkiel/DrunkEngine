use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use engine_project::{
    ProjectError,
    sections::{InputSettings, TimeSettings},
};
use engine_scene::{
    ComponentRegistry, ObjectId, Scene, SceneSnapshot,
    bevy_ecs::schedule::Schedule,
    components::Time,
    templates::{ObjectTemplate, default_scene},
};
use engine_scripting::{Frame, ScriptStatus, Scripting};
use serde_json::Value;

const MAX_UNDO_STEPS: usize = 100;

/// Several OS windows may draw at the same time. Updates closer together than
/// this are skipped, so that the game does not run once for each of them.
const MIN_UPDATE_INTERVAL: Duration = Duration::from_millis(5);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayState {
    #[default]
    Stopped,
    Playing,
    Paused,
}

/// Settings of the project that the running game uses.
#[derive(Clone, Debug, Default)]
pub(crate) struct GameSettings {
    pub time: TimeSettings,
    pub input: InputSettings,
}

/// The open scene and everything the editor knows about it: the selection, undo
/// steps, the file and whether the game is running.
///
/// Undo works by comparing the scene with a copy of it whenever the user has
/// finished an action. Tools only have to change the scene.
pub struct SceneEditor {
    scene: Scene,
    path: Option<PathBuf>,
    selection: Option<ObjectId>,

    undo: VecDeque<SceneSnapshot>,
    redo: Vec<SceneSnapshot>,
    /// The scene as of the last recorded change.
    recorded: SceneSnapshot,
    recorded_revision: u64,
    saved: SceneSnapshot,
    dirty: bool,

    schedule: Schedule,
    state: PlayState,
    before_play: Option<SceneSnapshot>,
    last_update: Option<Instant>,
    /// Time of the game that FixedUpdate has not covered yet.
    fixed_rest: f64,
    scripting: Scripting,
    pub(crate) settings: GameSettings,
    /// The user wants to play, but the scripts are still being compiled.
    play_when_compiled: bool,
}

impl SceneEditor {
    /// Starts with a new scene that has no file. `schedule` contains the systems
    /// that run while the game is playing.
    pub(crate) fn new(components: Arc<ComponentRegistry>, schedule: Schedule) -> Self {
        let mut scene = Scene::new(components);
        scene.world_mut().insert_resource(Time::default());
        let empty = scene.snapshot();
        let mut editor = Self {
            scene,
            path: None,
            selection: None,
            undo: VecDeque::new(),
            redo: Vec::new(),
            recorded: empty.clone(),
            recorded_revision: 0,
            saved: empty,
            dirty: false,
            schedule,
            state: PlayState::Stopped,
            before_play: None,
            last_update: None,
            fixed_rest: 0.0,
            scripting: Scripting::default(),
            settings: GameSettings::default(),
            play_when_compiled: false,
        };
        editor.reset_to_default(None);
        editor
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Changes can be undone, unless they are made while the game is running.
    pub fn scene_mut(&mut self) -> &mut Scene {
        &mut self.scene
    }

    /// `None` if the scene was never saved.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The name of the file without its extension.
    pub fn name(&self) -> String {
        self.path.as_deref().and_then(Path::file_stem).map_or_else(
            || "Untitled".to_owned(),
            |n| n.to_string_lossy().into_owned(),
        )
    }

    /// Whether there are changes that have not been saved.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Call after the file of the scene, or a folder it is in, was moved.
    pub fn file_moved(&mut self, from: &Path, to: &Path) {
        if let Some(path) = &self.path
            && let Ok(rest) = path.strip_prefix(from)
        {
            // Joining an empty path would add a trailing separator.
            self.path = Some(if rest.as_os_str().is_empty() {
                to.to_owned()
            } else {
                to.join(rest)
            });
        }
    }

    // Selection

    pub fn selection(&self) -> Option<ObjectId> {
        self.selection.filter(|id| self.scene.contains(*id))
    }

    pub fn select(&mut self, object: Option<ObjectId>) {
        self.selection = object;
    }

    /// Creates an object and selects it.
    pub fn create(&mut self, template: ObjectTemplate, parent: Option<ObjectId>) -> ObjectId {
        let id = template.create(&mut self.scene, parent);
        self.selection = Some(id);
        id
    }

    pub fn delete_selection(&mut self) {
        if let Some(id) = self.selection() {
            self.scene.remove(id);
            self.selection = None;
        }
    }

    pub fn duplicate_selection(&mut self) {
        if let Some(copy) = self.selection().and_then(|id| self.scene.duplicate(id)) {
            self.selection = Some(copy);
        }
    }

    // Undo

    pub fn can_undo(&self) -> bool {
        self.state == PlayState::Stopped && !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        self.state == PlayState::Stopped && !self.redo.is_empty()
    }

    pub fn undo(&mut self) {
        self.record_changes();
        if self.can_undo()
            && let Some(previous) = self.undo.pop_back()
        {
            self.redo.push(self.recorded.clone());
            self.restore(previous);
        }
    }

    pub fn redo(&mut self) {
        self.record_changes();
        if self.can_redo()
            && let Some(next) = self.redo.pop()
        {
            self.undo.push_back(self.recorded.clone());
            self.restore(next);
        }
    }

    /// Makes the changes since the last call one undo step. Call when the user is
    /// not in the middle of an action such as dragging or typing.
    pub(crate) fn record_changes(&mut self) {
        if self.state != PlayState::Stopped || self.scene.revision() == self.recorded_revision {
            return;
        }
        self.recorded_revision = self.scene.revision();
        let snapshot = self.scene.snapshot();
        if snapshot == self.recorded {
            return;
        }
        let previous = std::mem::replace(&mut self.recorded, snapshot);
        self.undo.push_back(previous);
        if self.undo.len() > MAX_UNDO_STEPS {
            self.undo.pop_front();
        }
        self.redo.clear();
        self.dirty = self.recorded != self.saved;
    }

    fn restore(&mut self, snapshot: SceneSnapshot) {
        self.scene.restore(&snapshot);
        self.recorded_revision = self.scene.revision();
        self.dirty = snapshot != self.saved;
        self.recorded = snapshot;
    }

    // Files

    /// Replaces the scene with a new one that has a camera and a light.
    pub(crate) fn reset_to_default(&mut self, path: Option<PathBuf>) {
        self.stop();
        self.scene.clear();
        default_scene(&mut self.scene);
        self.start_history(path);
    }

    /// Changes nothing if the file cannot be read.
    pub(crate) fn open(&mut self, path: &Path) -> Result<(), ProjectError> {
        let snapshot = SceneSnapshot::read(path)?;
        self.stop();
        self.scene.restore(&snapshot);
        self.start_history(Some(path.to_owned()));
        Ok(())
    }

    /// Stops the game first, because its changes must not be saved.
    pub(crate) fn save(&mut self, path: &Path) -> Result<(), ProjectError> {
        self.stop();
        self.record_changes();
        self.recorded.write(path)?;
        self.path = Some(path.to_owned());
        self.saved = self.recorded.clone();
        self.dirty = false;
        Ok(())
    }

    fn start_history(&mut self, path: Option<PathBuf>) {
        self.path = path;
        self.selection = None;
        self.undo.clear();
        self.redo.clear();
        self.recorded = self.scene.snapshot();
        self.recorded_revision = self.scene.revision();
        self.saved = self.recorded.clone();
        self.dirty = false;
    }

    // Playing

    pub fn play_state(&self) -> PlayState {
        self.state
    }

    /// Starts or continues the game. Waits until changed scripts are compiled.
    pub fn play(&mut self) {
        if self.state == PlayState::Stopped {
            self.scripting.compile_changes();
            match self.scripting.status() {
                ScriptStatus::Compiling => {
                    self.play_when_compiled = true;
                    return;
                }
                ScriptStatus::Failed if self.has_scripts() => {
                    log::error!("the scripts have errors; fix them to play");
                    return;
                }
                ScriptStatus::Failed | ScriptStatus::Empty | ScriptStatus::Ready => {}
            }
            self.start_game();
        }
        self.state = PlayState::Playing;
        self.last_update = None;
    }

    fn start_game(&mut self) {
        self.record_changes();
        self.before_play = Some(self.recorded.clone());
        self.fixed_rest = 0.0;
        let scale = self.settings.time.time_scale;
        self.scene.world_mut().insert_resource(Time {
            scale,
            ..Time::default()
        });
        self.scripting.start(scale);
    }

    fn has_scripts(&self) -> bool {
        let objects = self.scene.descendants(None);
        objects.iter().any(|id| !self.scene.scripts(*id).is_empty())
    }

    pub fn pause(&mut self) {
        if self.state == PlayState::Playing {
            self.state = PlayState::Paused;
        }
    }

    /// Ends the game and undoes everything that changed since it started.
    pub fn stop(&mut self) {
        self.play_when_compiled = false;
        self.scripting.stop(&mut self.scene);
        self.state = PlayState::Stopped;
        if let Some(snapshot) = self.before_play.take() {
            self.restore(snapshot);
        }
    }

    /// Runs one fixed step and pauses.
    pub fn step(&mut self) {
        if self.state == PlayState::Stopped {
            self.play();
            if self.state == PlayState::Stopped {
                return;
            }
        }
        self.state = PlayState::Paused;
        self.run_frame(self.settings.time.fixed_timestep);
    }

    /// Runs the systems and scripts if the game is playing.
    pub(crate) fn update(&mut self, now: Instant) {
        if self.state != PlayState::Playing {
            return;
        }
        let Some(last) = self.last_update else {
            self.last_update = Some(now);
            return;
        };
        let delta = now.duration_since(last);
        if delta >= MIN_UPDATE_INTERVAL {
            self.last_update = Some(now);
            self.run_frame(delta.as_secs_f64().min(self.settings.time.maximum_timestep));
        }
    }

    /// Runs scripts, then systems, then LateUpdate of scripts. `unscaled_delta` is
    /// in seconds.
    fn run_frame(&mut self, unscaled_delta: f64) {
        let mut time = self
            .scene
            .world()
            .get_resource::<Time>()
            .copied()
            .unwrap_or_default();
        let delta = unscaled_delta * time.scale;
        time.delta = delta as f32;
        time.elapsed += delta;
        self.scene.world_mut().insert_resource(time);

        let fixed_delta = self.settings.time.fixed_timestep.max(0.001);
        self.fixed_rest += delta;
        let fixed_steps = (self.fixed_rest / fixed_delta).floor();
        self.fixed_rest -= fixed_steps * fixed_delta;

        let frame = Frame {
            time: time.elapsed,
            delta,
            unscaled_delta,
            fixed_delta,
        };
        self.scripting.update(
            &mut self.scene,
            &frame,
            fixed_steps as u32,
            &self.settings.input.axes,
        );
        self.schedule.run(self.scene.world_mut());
        self.scripting.late_update(&mut self.scene);
        if let Some(selection) = self.selection() {
            self.scripting.save_values(&mut self.scene, selection);
        }
    }

    // Scripts

    /// Compiled scripts and the input of the game.
    pub fn scripting(&self) -> &Scripting {
        &self.scripting
    }

    pub fn scripting_mut(&mut self) -> &mut Scripting {
        &mut self.scripting
    }

    /// Makes the scripts of a project available.
    pub(crate) fn open_project(&mut self, root: &Path) {
        self.stop();
        let registry = self.scene.registry().clone();
        self.scripting.open_project(root, &registry);
    }

    /// Compiles changed scripts. Call regularly.
    pub(crate) fn poll_scripts(&mut self, now: Instant) {
        self.scripting.poll(now);
        if self.play_when_compiled && self.scripting.status() != ScriptStatus::Compiling {
            self.play_when_compiled = false;
            self.play();
        }
    }

    /// Adds a script and the components it requires.
    pub fn add_script(&mut self, id: ObjectId, class: &str) {
        let requires = self
            .scripting
            .class(class)
            .map(|class| class.requires.clone())
            .unwrap_or_default();
        // First, so that scripts that require each other do not repeat forever.
        self.scene.add_script(id, class);
        for required in requires {
            if self.scene.registry().get(&required).is_some() {
                if !self.scene.has_component(id, &required) {
                    self.scene.add_component(id, &required);
                }
            } else if !self.scene.scripts(id).iter().any(|s| s.class == required) {
                self.add_script(id, &required);
            }
        }
    }

    /// Changes a field of a script, also in the running game. `None` goes back to
    /// the value in the code.
    pub fn set_script_value(
        &mut self,
        id: ObjectId,
        class: &str,
        field: &str,
        value: Option<Value>,
    ) {
        self.scripting
            .set_value(&mut self.scene, id, class, field, value);
    }

    pub fn set_script_enabled(&mut self, id: ObjectId, class: &str, enabled: bool) {
        self.scripting
            .set_enabled(&mut self.scene, id, class, enabled);
    }
}

#[cfg(test)]
mod tests {
    use engine_scene::{
        bevy_ecs::system::{Query, Res},
        components::Transform,
    };

    use super::*;

    fn move_objects(time: Res<Time>, mut transforms: Query<&mut Transform>) {
        for mut transform in &mut transforms {
            transform.position.x += time.delta;
        }
    }

    fn editor() -> SceneEditor {
        let mut schedule = Schedule::default();
        schedule.add_systems(move_objects);
        SceneEditor::new(
            Arc::new(ComponentRegistry::with_engine_components()),
            schedule,
        )
    }

    fn x(editor: &SceneEditor, id: ObjectId) -> f32 {
        editor
            .scene()
            .component::<Transform>(id)
            .unwrap()
            .position
            .x
    }

    fn set_x(editor: &mut SceneEditor, id: ObjectId, x: f32) {
        editor
            .scene_mut()
            .edit_component(id, |t: &mut Transform| t.position.x = x);
    }

    #[test]
    fn undo_and_redo_restore_the_scene_and_the_selection() {
        let mut editor = editor();
        assert!(!editor.can_undo());
        assert!(!editor.is_dirty());

        let id = editor.create(ObjectTemplate::Empty, None);
        editor.record_changes();
        // Everything between two calls is one step.
        set_x(&mut editor, id, 1.0);
        set_x(&mut editor, id, 2.0);
        editor.record_changes();
        editor.record_changes();
        assert!(editor.is_dirty());

        editor.undo();
        assert_eq!(x(&editor, id), 0.0);
        assert_eq!(editor.selection(), Some(id));
        editor.undo();
        assert_eq!(editor.selection(), None);
        assert!(!editor.is_dirty());
        assert!(!editor.can_undo());

        editor.redo();
        editor.redo();
        assert_eq!(x(&editor, id), 2.0);
        assert!(!editor.can_redo());

        // A new change discards what was undone.
        editor.undo();
        set_x(&mut editor, id, 5.0);
        editor.record_changes();
        assert!(!editor.can_redo());
    }

    #[test]
    fn stop_discards_changes_of_the_running_game() {
        let mut editor = editor();
        let id = editor.create(ObjectTemplate::Empty, None);
        let start = Instant::now();
        editor.update(start);
        assert_eq!(x(&editor, id), 0.0);

        editor.play();
        editor.update(start);
        editor.update(start + Duration::from_millis(50));
        assert!((x(&editor, id) - 0.05).abs() < 1e-4);
        // Too soon after the last one.
        editor.update(start + Duration::from_millis(51));
        assert!((x(&editor, id) - 0.05).abs() < 1e-4);
        // Long frames are limited.
        editor.update(start + Duration::from_secs(60));
        assert!((x(&editor, id) - 0.15).abs() < 1e-4);

        editor.pause();
        editor.update(start + Duration::from_secs(61));
        assert!((x(&editor, id) - 0.15).abs() < 1e-4);
        editor.step();
        assert!((x(&editor, id) - 0.17).abs() < 1e-4);
        assert_eq!(editor.play_state(), PlayState::Paused);

        editor.delete_selection();
        editor.record_changes();
        assert!(!editor.can_undo());
        editor.stop();
        assert_eq!(x(&editor, id), 0.0);
        // Creating the object is still the only step.
        editor.undo();
        assert!(!editor.scene().contains(id));
        assert!(!editor.can_undo());
    }

    #[test]
    fn moving_files_updates_the_path() {
        let mut editor = editor();
        assert_eq!(editor.name(), "Untitled");
        editor.path = Some(PathBuf::from("/a/b/Main.scene"));
        editor.file_moved(Path::new("/a/b"), Path::new("/a/c"));
        assert_eq!(editor.path(), Some(Path::new("/a/c/Main.scene")));
        editor.file_moved(Path::new("/a/c/Main.scene"), Path::new("/a/c/Level.scene"));
        assert_eq!(editor.path(), Some(Path::new("/a/c/Level.scene")));
        editor.file_moved(Path::new("/x"), Path::new("/y"));
        assert_eq!(editor.name(), "Level");
    }
}
