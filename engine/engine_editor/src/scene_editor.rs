use std::{
    collections::{HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use engine_core::FrameRate;
use engine_physics::{Physics, PhysicsConfig};
use engine_project::{
    ProjectError,
    sections::{GraphicsSettings, InputSettings, PhysicsSettings, PlayerSettings, TimeSettings},
};
use engine_scene::{
    ComponentRegistry, ObjectCopy, ObjectId, Scene, SceneSnapshot, SnapshotCache,
    assets::{Assets, SortingLayers},
    bevy_ecs::schedule::Schedule,
    components::Time,
    engine_assets::{AssetLibrary, TextureSettings},
    glam::{Mat4, Vec2, Vec3},
    input::EventSystem,
    render::game_camera,
    templates::{ObjectTemplate, default_scene},
    ui::{
        RectTransform,
        events::{self, PointerButton, UiInput, UiMessage, UiState},
        is_element,
    },
};
use engine_scripting::{
    Application, Frame, ScriptStatus, Scripting, engine_input::KeySet, engine_input::key_number,
    read_input_actions,
};
use serde_json::Value;

const MAX_UNDO_STEPS: usize = 100;

/// Shorter steps in seconds would make a frame take forever.
const MIN_FIXED_DELTA: f64 = 0.001;

/// The scripts of this many selected objects are read in every frame of a running game.
/// If there are more, only those of the last one are, to keep the game fast.
const MAX_SHOWN_SCRIPTS: usize = 50;

/// A frame may start this much too early because of a frame rate limit. Waiting is not
/// more exact than this.
const TIMER_PRECISION: Duration = Duration::from_micros(1000);

/// If the fixed steps of one frame take longer than this, the rest of them is left
/// out. The game then runs slower than it should. Otherwise every frame would have to
/// catch up on more steps than the one before, until nothing moves any more.
const MAX_FIXED_TIME: Duration = Duration::from_millis(50);

/// Until the Game window has been open.
const DEFAULT_SCREEN_SIZE: Vec2 = Vec2::new(1920.0, 1080.0);

const ASSET_CHECK_INTERVAL: Duration = Duration::from_secs(1);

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
    pub player: PlayerSettings,
    pub time: TimeSettings,
    pub input: InputSettings,
    pub physics: PhysicsSettings,
    pub graphics: GraphicsSettings,
    /// The names of the layers, in the order of their numbers.
    pub layers: Vec<String>,
    pub sorting_layers: Vec<String>,
}

/// How much work physics is in the running game.
#[derive(Clone, Copy, Debug, Default)]
pub struct PhysicsStats {
    /// The time that the last fixed step took.
    pub step_time: Duration,
    /// The number of objects that move or could start to move.
    pub active_bodies: usize,
}

/// The open scene and everything the editor knows about it: the selection, undo
/// steps, the file and whether the game is running.
///
/// Undo works by comparing the scene with a copy of it whenever the user has
/// finished an action. Tools only have to change the scene.
pub struct SceneEditor {
    scene: Scene,
    path: Option<PathBuf>,
    /// The one selected last is at the end. Some may not exist any more.
    selection: Vec<ObjectId>,
    /// A file in the project. Never together with objects.
    selected_asset: Option<PathBuf>,
    /// Copied objects and where they were in the world.
    clipboard: Vec<(ObjectCopy, Mat4)>,

    undo: VecDeque<SceneSnapshot>,
    redo: Vec<SceneSnapshot>,
    /// The scene as of the last recorded change.
    recorded: SceneSnapshot,
    snapshot_cache: SnapshotCache,
    recorded_revision: u64,
    saved: SceneSnapshot,
    dirty: bool,

    schedule: Schedule,
    state: PlayState,
    before_play: Option<SceneSnapshot>,
    last_update: Option<Instant>,
    /// When the next frame is due with a frame rate limit.
    next_update: Option<Instant>,
    frame_rate: FrameRate,
    /// Time of the game that FixedUpdate has not covered yet.
    fixed_rest: f64,
    scripting: Scripting,
    pub(crate) settings: GameSettings,
    physics_stats: PhysicsStats,
    /// The user wants to play, but the scripts are still being compiled.
    play_when_compiled: bool,
    /// The size of the picture in the Game window in pixels.
    screen_size: Vec2,
    assets_checked_at: Option<Instant>,
}

impl SceneEditor {
    /// Starts with a new scene that has no file. `schedule` contains the systems
    /// that run while the game is playing.
    pub fn new(components: Arc<ComponentRegistry>, schedule: Schedule) -> Self {
        let mut scene = Scene::new(components);
        scene.world_mut().insert_resource(Time::default());
        let empty = scene.snapshot();
        let mut editor = Self {
            scene,
            path: None,
            selection: Vec::new(),
            selected_asset: None,
            clipboard: Vec::new(),
            undo: VecDeque::new(),
            redo: Vec::new(),
            recorded: empty.clone(),
            snapshot_cache: SnapshotCache::default(),
            recorded_revision: 0,
            saved: empty,
            dirty: false,
            schedule,
            state: PlayState::Stopped,
            before_play: None,
            last_update: None,
            next_update: None,
            frame_rate: FrameRate::default(),
            fixed_rest: 0.0,
            scripting: Scripting::default(),
            settings: GameSettings::default(),
            physics_stats: PhysicsStats::default(),
            play_when_compiled: false,
            screen_size: DEFAULT_SCREEN_SIZE,
            assets_checked_at: None,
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

    /// The object that was selected last. Tools that work with one object use it.
    pub fn selection(&self) -> Option<ObjectId> {
        let exists = |id: &&ObjectId| self.scene.contains(**id);
        self.selection.iter().rev().find(exists).copied()
    }

    /// All selected objects, in the order in which they were selected.
    pub fn selected(&self) -> Vec<ObjectId> {
        let exists = |id: &ObjectId| self.scene.contains(*id);
        self.selection.iter().copied().filter(exists).collect()
    }

    /// The selected objects in the order of the hierarchy, without those that are below
    /// another one. For actions that include everything below an object.
    pub fn selected_roots(&self) -> Vec<ObjectId> {
        let selected: HashSet<_> = self.selection.iter().copied().collect();
        let mut roots = Vec::new();
        self.scene.visit_hierarchy(|object, _, _| {
            let is_selected = selected.contains(&object.id());
            if is_selected {
                roots.push(object.id());
            }
            !is_selected
        });
        roots
    }

    pub fn is_selected(&self, object: ObjectId) -> bool {
        self.selection.contains(&object)
    }

    /// Selects only this object, or nothing.
    pub fn select(&mut self, object: Option<ObjectId>) {
        self.selected_asset = None;
        self.selection = object.into_iter().collect();
    }

    /// Selects only these objects. The last one becomes the [`selection`](Self::selection).
    pub fn select_all(&mut self, objects: Vec<ObjectId>) {
        self.selected_asset = None;
        self.selection = objects;
    }

    /// Adds objects to the selection.
    pub fn select_more(&mut self, objects: impl IntoIterator<Item = ObjectId>) {
        self.selected_asset = None;
        let mut known: HashSet<_> = self.selection.iter().copied().collect();
        let new = objects.into_iter().filter(|id| known.insert(*id));
        self.selection.extend(new);
    }

    /// Adds an object to the selection, or removes it if it is selected.
    pub fn toggle_selection(&mut self, object: ObjectId) {
        self.selected_asset = None;
        if self.is_selected(object) {
            self.selection.retain(|id| *id != object);
        } else {
            self.selection.push(object);
        }
    }

    /// The file whose import settings the Inspector shows.
    pub fn selected_asset(&self) -> Option<&Path> {
        self.selected_asset.as_deref()
    }

    /// Selects a file instead of objects.
    pub fn select_asset(&mut self, path: Option<PathBuf>) {
        if path.is_some() {
            self.selection.clear();
        }
        self.selected_asset = path;
    }

    /// Creates an object and selects it.
    pub fn create(&mut self, template: ObjectTemplate, parent: Option<ObjectId>) -> ObjectId {
        let id = template.create(&mut self.scene, parent);
        self.select(Some(id));
        id
    }

    pub fn delete_selection(&mut self) {
        for id in self.selected_roots() {
            self.scene.remove(id);
        }
        self.select(None);
    }

    /// The copy of one object is placed after it, copies of several at the end.
    pub fn duplicate_selection(&mut self) {
        let copies = match self.selected_roots().as_slice() {
            [] => return,
            [id] => self.scene.duplicate(*id).into_iter().collect(),
            ids => ids
                .iter()
                .filter_map(|id| {
                    let copy = self.scene.copy(*id)?;
                    let parent = self.scene.parent(*id);
                    self.scene.paste(&copy, parent)
                })
                .collect(),
        };
        self.select_all(copies);
    }

    /// Remembers the selected objects for [`paste`](Self::paste), also for other scenes.
    /// Returns their names.
    pub fn copy_selection(&mut self) -> Vec<String> {
        let roots = self.selected_roots();
        if roots.is_empty() {
            return Vec::new();
        }
        self.clipboard = roots
            .iter()
            .filter_map(|id| Some((self.scene.copy(*id)?, self.scene.world_matrix(*id))))
            .collect();
        roots
            .iter()
            .filter_map(|id| Some(self.scene.object(*id)?.name.clone()))
            .collect()
    }

    pub fn can_paste(&self) -> bool {
        !self.clipboard.is_empty()
    }

    /// Adds the copied objects next to the selected object, at the place in the world
    /// where they were copied, and selects them.
    pub fn paste(&mut self) {
        let parent = self.selection().and_then(|id| self.scene.parent(id));
        let mut pasted = Vec::new();
        for (copy, matrix) in &self.clipboard {
            if let Some(id) = self.scene.paste(copy, parent) {
                self.scene.set_world_matrix(id, *matrix);
                pasted.push(id);
            }
        }
        if !pasted.is_empty() {
            self.select_all(pasted);
        }
    }

    /// Repeats the selected objects along the axes of the world. `counts` include the
    /// original, and `spacing` is the distance from one to the next. With `group`, the
    /// copies are put below a new empty object. Selects what was added.
    pub fn duplicate_as_grid(&mut self, counts: [u32; 3], spacing: Vec3, group: bool) {
        let mut added = Vec::new();
        for id in self.selected_roots() {
            let (Some(copy), Some(object)) = (self.scene.copy(id), self.scene.object(id)) else {
                continue;
            };
            let group_name = format!("{} Grid", object.name);
            let matrix = self.scene.world_matrix(id);
            let mut parent = self.scene.parent(id);
            if group {
                let group = self.scene.create(&group_name, parent);
                parent = Some(group);
                added.push(group);
            }
            let [x_count, y_count, z_count] = counts;
            for y in 0..y_count {
                for z in 0..z_count {
                    for x in 0..x_count {
                        if (x, y, z) == (0, 0, 0) {
                            continue;
                        }
                        let Some(copy) = self.scene.paste(&copy, parent) else {
                            continue;
                        };
                        let offset = Vec3::new(x as f32, y as f32, z as f32) * spacing;
                        if is_element(&self.scene, copy) {
                            // Its transform does not decide where it is.
                            self.scene.edit_component(copy, |rect: &mut RectTransform| {
                                rect.anchored_position += offset.truncate();
                            });
                        } else {
                            let moved = Mat4::from_translation(offset) * matrix;
                            self.scene.set_world_matrix(copy, moved);
                        }
                        if !group {
                            added.push(copy);
                        }
                    }
                }
            }
        }
        if !added.is_empty() {
            self.select_all(added);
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
            self.restore_changes(previous);
        }
    }

    pub fn redo(&mut self) {
        self.record_changes();
        if self.can_redo()
            && let Some(next) = self.redo.pop()
        {
            self.undo.push_back(self.recorded.clone());
            self.restore_changes(next);
        }
    }

    /// Makes the changes since the last call one undo step. Call when the user is
    /// not in the middle of an action such as dragging or typing.
    pub(crate) fn record_changes(&mut self) {
        if self.state != PlayState::Stopped || self.scene.revision() == self.recorded_revision {
            return;
        }
        self.recorded_revision = self.scene.revision();
        let snapshot = self.scene.snapshot_changes(&mut self.snapshot_cache);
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

    /// The scene has to be as it was recorded last.
    fn restore_changes(&mut self, snapshot: SceneSnapshot) {
        self.scene.restore_changes(&self.recorded, &snapshot);
        self.was_restored(snapshot);
    }

    fn restore(&mut self, snapshot: SceneSnapshot) {
        self.scene.restore(&snapshot);
        self.was_restored(snapshot);
    }

    fn was_restored(&mut self, snapshot: SceneSnapshot) {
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
        self.select(None);
        self.undo.clear();
        self.redo.clear();
        self.recorded = self.scene.snapshot_changes(&mut self.snapshot_cache);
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
        self.frame_rate.reset();
        let scale = self.settings.time.time_scale;
        self.scene.world_mut().insert_resource(Time {
            scale,
            ..Time::default()
        });
        Physics::start(
            self.scene.world_mut(),
            PhysicsConfig::new(&self.settings.physics),
            self.settings.time.fixed_timestep.max(MIN_FIXED_DELTA) as f32,
            self.scripting.listeners(),
        );
        UiState::start(self.scene.world_mut());
        let actions = read_input_actions(self.assets());
        self.scripting.input.start(actions);
        self.scripting.set_application(&Application {
            company: self.settings.player.company_name.clone(),
            product: self.settings.player.product_name.clone(),
        });
        self.scripting.set_layers(&self.settings.layers);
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
        Physics::stop(self.scene.world_mut());
        UiState::stop(self.scene.world_mut());
        self.physics_stats = PhysicsStats::default();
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

    /// Runs one frame of the game if it is playing and the frame rate limit allows it.
    pub(crate) fn update(&mut self, now: Instant) {
        if self.state != PlayState::Playing {
            return;
        }
        let Some(last) = self.last_update else {
            self.last_update = Some(now);
            self.next_update = None;
            return;
        };
        if self.time_to_update(now) > TIMER_PRECISION {
            return;
        }
        let limit = self.settings.graphics.frame_rate_limit;
        self.next_update = (limit > 0).then(|| {
            let interval = Duration::from_secs(1) / limit;
            // Counted from when the frame was due, so that waiting too long once does
            // not make the game slower.
            let due = self.next_update.unwrap_or(now) + interval;
            due.max(now)
        });
        let delta = now.duration_since(last);
        self.last_update = Some(now);
        self.frame_rate.record(delta);
        self.run_frame(delta.as_secs_f64().min(self.settings.time.maximum_timestep));
    }

    /// Reads the input of the player, lets user interfaces react to it, then runs the
    /// fixed steps of scripts and physics that are due, then Update of scripts, then systems, then LateUpdate of scripts. `unscaled_delta` is in
    /// seconds.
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

        let fixed_delta = self.settings.time.fixed_timestep.max(MIN_FIXED_DELTA);
        self.fixed_rest += delta;
        let fixed_steps = (self.fixed_rest / fixed_delta).floor();
        self.fixed_rest -= fixed_steps * fixed_delta;

        let frame = Frame {
            time: time.elapsed,
            delta,
            unscaled_delta,
            fixed_delta,
        };
        self.scripting.input.update(unscaled_delta);
        let messages = self.update_ui(unscaled_delta);
        let axes = &self.settings.input.axes;
        self.scripting
            .begin_frame(&mut self.scene, &frame, axes, &messages);
        self.run_fixed_steps(fixed_steps as u32, fixed_delta as f32);
        let fraction = (self.fixed_rest / fixed_delta) as f32;
        Physics::show(self.scene.world_mut(), fraction);

        self.scripting.update(&mut self.scene);
        self.schedule.run(self.scene.world_mut());
        self.scripting.late_update(&mut self.scene);
        let shown = if self.selection.len() <= MAX_SHOWN_SCRIPTS {
            self.selected()
        } else {
            self.selection().into_iter().collect()
        };
        for id in shown {
            self.scripting.save_values(&mut self.scene, id);
        }
    }

    /// Lets the user interfaces of the game react to the input of this frame.
    fn update_ui(&mut self, delta: f64) -> Vec<UiMessage> {
        let world = self.scene.world_mut();
        let events = world.query::<&EventSystem>().iter(world).next().cloned();
        let input = &self.scripting.input;
        let state = input.state();
        let actions = events.map_or(0, |events| events.actions.0);
        let navigation = input.navigation(actions);
        let has = |keys: KeySet, name| key_number(name).is_some_and(|key| keys.contains(key));
        let buttons = ["Mouse0", "Mouse1", "Mouse2"].map(|name| PointerButton {
            pressed: has(state.pressed, name),
            released: has(state.released, name),
        });
        let ui_input = UiInput {
            pointer: input.is_mouse_inside().then(|| Vec2::from(state.mouse)),
            buttons,
            scroll: state.scroll.into(),
            direction: navigation.direction.into(),
            submit: navigation.submit,
            cancel: navigation.cancel,
            time: input.time(),
            delta: delta as f32,
        };
        // Only canvases in the world depend on it.
        let (_, is_in_world) = events::find_canvases(self.scene.world_mut());
        let camera = is_in_world
            .then(|| game_camera(&self.scene, self.screen_size))
            .flatten()
            .map(|(_, from)| from);
        events::update(&mut self.scene, &ui_input, camera, self.screen_size)
    }

    fn run_fixed_steps(&mut self, count: u32, delta: f32) {
        let world = self.scene.world_mut();
        if let Some(mut physics) = world.get_resource_mut::<Physics>() {
            physics.configure(PhysicsConfig::new(&self.settings.physics), delta);
        }
        // Without scripts nobody sees where objects are between two steps.
        let has_scripts = self.scripting.is_running();
        if count > 0 && has_scripts {
            Physics::hide_interpolation(world);
        }
        let start = Instant::now();
        for _ in 0..count {
            self.scripting.fixed_update(&mut self.scene);
            let step_start = Instant::now();
            let messages = Physics::step(self.scene.world_mut(), has_scripts);
            self.physics_stats.step_time = step_start.elapsed();
            self.scripting.send_collisions(&mut self.scene, &messages);
            if start.elapsed() > MAX_FIXED_TIME {
                break;
            }
        }
        if let Some(physics) = self.scene.world().get_resource::<Physics>() {
            self.physics_stats.active_bodies = physics.active_bodies();
        }
    }

    /// The frame rate of the running game, or of the last one. Starts again with every
    /// game.
    pub fn frame_rate(&self) -> &FrameRate {
        &self.frame_rate
    }

    /// Forgets the frames measured so far.
    pub fn reset_frame_rate(&mut self) {
        self.frame_rate.reset();
    }

    /// Whether frames wait for the screen. Settings of the project only apply to the
    /// running game, because the editor itself draws only when something changes.
    pub(crate) fn uses_vertical_sync(&self) -> bool {
        self.state != PlayState::Playing || self.settings.graphics.vertical_sync
    }

    /// How long to wait until the running game needs its next frame.
    pub(crate) fn time_to_update(&self, now: Instant) -> Duration {
        self.next_update
            .map_or(Duration::ZERO, |next| next.saturating_duration_since(now))
    }

    /// Zero while the game is stopped.
    pub fn physics_stats(&self) -> PhysicsStats {
        self.physics_stats
    }

    /// The names of the layers of the project. Layers without a name are empty or
    /// missing at the end.
    pub fn layers(&self) -> &[String] {
        &self.settings.layers
    }

    /// The names of the sorting layers of the project, from the back to the front.
    pub fn sorting_layers(&self) -> &[String] {
        &self.settings.sorting_layers
    }

    pub(crate) fn set_settings(&mut self, settings: GameSettings) {
        let layers = SortingLayers(settings.sorting_layers.clone());
        if self.scene.world().get_resource() != Some(&layers) {
            self.scene.world_mut().insert_resource(layers);
        }
        self.settings = settings;
    }

    /// The size of the screen of the game in pixels, for canvases on it.
    pub fn screen_size(&self) -> Vec2 {
        self.screen_size
    }

    /// Called by the Game window.
    pub fn set_screen_size(&mut self, size: Vec2) {
        self.screen_size = size.max(Vec2::ONE);
    }

    // Assets

    pub fn assets(&self) -> &Assets {
        self.scene.world().resource::<Assets>()
    }

    /// Changes how an image is imported, and saves that.
    pub fn set_texture_settings(
        &mut self,
        path: &Path,
        settings: TextureSettings,
    ) -> Result<(), ProjectError> {
        let mut assets = self.scene.world_mut().resource_mut::<Assets>();
        assets.set_texture_settings(path, settings)
    }

    /// Imports files that were added or changed. Call regularly. A running game is not
    /// interrupted, unless its files are changed by the editor.
    pub(crate) fn poll_assets(&mut self, now: Instant) {
        let is_recent = |time| now.duration_since(time) < ASSET_CHECK_INTERVAL;
        if self.state == PlayState::Playing || self.assets_checked_at.is_some_and(is_recent) {
            return;
        }
        self.assets_checked_at = Some(now);
        self.import_changes();
    }

    /// Imports files that were added or changed now. For tools that have just written one.
    pub fn import_changes(&mut self) {
        if let Some(changes) = self.assets().check() {
            let mut assets = self.scene.world_mut().resource_mut::<Assets>();
            assets.apply(changes);
            let actions = read_input_actions(self.assets());
            self.scripting.set_input_actions(actions);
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

    /// Makes the assets and scripts of a project available.
    pub(crate) fn open_project(&mut self, root: &Path, assets_folder: PathBuf) {
        self.stop();
        self.selected_asset = None;
        let assets = Assets::new(AssetLibrary::open(assets_folder));
        self.scene.world_mut().insert_resource(assets);
        let registry = self.scene.registry().clone();
        let actions = read_input_actions(self.assets());
        self.scripting.open_project(root, &registry);
        self.scripting.set_input_actions(actions);
        self.scripting.compile_changes();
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
    use engine_project::{Project, assets};
    use engine_scene::{
        bevy_ecs::system::{Query, Res},
        components::Transform,
        templates::UiTemplate,
        ui::Toggle,
    };
    use engine_scripting::engine_input::InputFrame;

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

    /// Without scripts, and therefore without .NET.
    #[test]
    fn user_interfaces_react_while_playing() {
        let mut editor = editor();
        let toggle = editor.create(ObjectTemplate::Ui(UiTemplate::Toggle), None);
        editor.set_screen_size(Vec2::new(800.0, 600.0));
        editor.play();
        let start = Instant::now();
        editor.update(start);
        let is_on =
            |editor: &SceneEditor| editor.scene().component::<Toggle>(toggle).unwrap().is_on;
        let mut button = KeySet::default();
        button.insert(key_number("Mouse0").unwrap());
        let none = KeySet::default();
        for (step, (held, pressed, released)) in [(button, button, none), (none, none, button)]
            .into_iter()
            .enumerate()
        {
            assert!(is_on(&editor));
            editor.scripting_mut().input.add(InputFrame {
                held,
                pressed,
                released,
                mouse: [410.0, 300.0],
                is_mouse_inside: true,
                ..Default::default()
            });
            editor.update(start + Duration::from_millis(20 * (step as u64 + 1)));
        }
        assert!(!is_on(&editor));
        editor.stop();
        assert!(is_on(&editor));
    }

    /// The projects for manual tests must keep up with changes of the formats.
    #[test]
    fn test_projects_can_be_opened() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test_projects");
        let mut folders = vec![root];
        let mut count = 0;
        while let Some(folder) = folders.pop() {
            if !folder.join("project.json").exists() {
                let entries = std::fs::read_dir(&folder).unwrap();
                let paths = entries.map(|entry| entry.unwrap().path());
                folders.extend(paths.filter(|path| path.is_dir()));
                continue;
            }
            count += 1;
            assert!(
                folder.join("TEST_CASES.md").exists(),
                "{}",
                folder.display()
            );
            let project = Project::open(&folder).unwrap();
            let assets = AssetLibrary::open(project.assets_folder());
            let files = assets.all_input_actions().len();
            assert_eq!(read_input_actions(&assets).len(), files);
            let scenes = assets::list(&project.assets_folder().join("Scenes")).unwrap();
            for scene in scenes.iter().filter(|entry| entry.is_scene()) {
                let mut editor = editor();
                editor.open(&scene.path).unwrap();
                let scene = editor.scene();
                for id in scene.descendants(None) {
                    assert!(scene.unused_components(id).is_empty(), "{id:?}");
                }
            }
        }
        assert!(count > 0);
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
    fn physics_runs_in_fixed_steps_while_playing() {
        let mut editor = editor();
        let id = editor.create(ObjectTemplate::Empty, None);
        editor
            .scene_mut()
            .add_component(id, engine_scene::physics::RIGIDBODY);
        let y = |editor: &SceneEditor| editor.scene().world_matrix(id).w_axis.y;
        let start = Instant::now();
        editor.play();
        for frame in 0..=100 {
            editor.update(start + Duration::from_millis(10) * frame);
        }
        // Although a system changes the position in every frame.
        assert!((y(&editor) + 4.905).abs() < 0.2, "{}", y(&editor));
        assert!((x(&editor, id) - 1.0).abs() < 1e-3);
        assert_eq!(editor.physics_stats().active_bodies, 1);
        editor.stop();
        assert_eq!(y(&editor), 0.0);
        assert_eq!(editor.physics_stats().active_bodies, 0);
    }

    #[test]
    fn several_objects_are_changed_together() {
        let mut editor = editor();
        let parent = editor.create(ObjectTemplate::Empty, None);
        let child = editor.create(ObjectTemplate::Empty, Some(parent));
        let other = editor.create(ObjectTemplate::Empty, None);
        let count = editor.scene().descendants(None).len();
        editor.select(None);
        for id in [other, child, parent] {
            editor.toggle_selection(id);
        }
        assert_eq!(editor.selected(), [other, child, parent]);
        assert_eq!(editor.selection(), Some(parent));
        // The child comes with its parent.
        assert_eq!(editor.selected_roots(), [parent, other]);

        editor.duplicate_selection();
        assert_eq!(editor.selected().len(), 2);
        assert!(!editor.is_selected(parent));
        assert_eq!(editor.scene().descendants(None).len(), count + 3);
        editor.delete_selection();
        assert_eq!(editor.scene().descendants(None).len(), count);

        editor.select_all(vec![child]);
        editor.select_more([other, child]);
        assert_eq!(editor.selected(), [child, other]);
        editor.toggle_selection(other);
        assert_eq!(editor.selected(), [child]);
    }

    #[test]
    fn copies_are_pasted_where_they_were() {
        let mut editor = editor();
        let parent = editor.create(ObjectTemplate::Empty, None);
        set_x(&mut editor, parent, 2.0);
        let child = editor.create(ObjectTemplate::Empty, Some(parent));
        set_x(&mut editor, child, 3.0);
        assert!(!editor.can_paste());
        editor.copy_selection();
        editor.select(None);
        editor.paste();
        let pasted = editor.selection().unwrap();
        assert_eq!(editor.scene().parent(pasted), None);
        assert_eq!(x(&editor, pasted), 5.0);

        // Next to the selected object, also after the original is gone.
        editor.select(Some(child));
        editor.paste();
        assert_eq!(editor.scene().siblings(Some(parent)).len(), 2);
        assert_eq!(x(&editor, editor.selection().unwrap()), 3.0);
    }

    #[test]
    fn grids_have_the_size_that_was_asked_for() {
        let mut editor = editor();
        let id = editor.create(ObjectTemplate::Empty, None);
        set_x(&mut editor, id, 1.0);
        editor.duplicate_as_grid([3, 2, 4], Vec3::new(2.0, 3.0, 4.0), true);
        let group = editor.selection().unwrap();
        let copies = editor.scene().siblings(Some(group));
        assert_eq!(copies.len(), 3 * 2 * 4 - 1);
        let last = editor.scene().world_matrix(copies[22]).w_axis.truncate();
        assert_eq!(last, Vec3::new(5.0, 3.0, 12.0));

        editor.select(Some(id));
        editor.duplicate_as_grid([2, 1, 1], Vec3::ONE, false);
        assert_eq!(editor.selected().len(), 1);
        assert_eq!(x(&editor, editor.selection().unwrap()), 2.0);
    }

    #[test]
    fn the_frame_rate_can_be_limited() {
        let mut editor = editor();
        editor.settings.graphics.frame_rate_limit = 50;
        let start = Instant::now();
        editor.play();
        // Something else draws the editor much more often.
        for frame in 0..=1000 {
            editor.update(start + Duration::from_millis(1) * frame);
        }
        let average = editor.frame_rate().summary().average.unwrap();
        assert!((average - 50.0).abs() < 3.0, "{average}");
        assert!(editor.uses_vertical_sync());
        editor.settings.graphics.vertical_sync = false;
        assert!(!editor.uses_vertical_sync());
        editor.stop();
        // The result can still be read.
        assert!(editor.uses_vertical_sync());
        assert!(editor.frame_rate().frames() > 40);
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

    #[test]
    fn grids_of_elements_move_their_rectangles() {
        let mut editor = editor();
        let image = ObjectTemplate::Ui(UiTemplate::Image);
        editor.create(image, None);
        editor.duplicate_as_grid([2, 1, 1], Vec3::new(120.0, 0.0, 0.0), false);
        let copy = editor.selection().unwrap();
        let rect = editor.scene().component::<RectTransform>(copy).unwrap();
        assert_eq!(rect.anchored_position, Vec2::new(120.0, 0.0));
        assert!(editor.scene().parent(copy).is_some());

        // Files and objects are never selected together.
        editor.select_asset(Some(PathBuf::from("a.png")));
        assert_eq!(editor.selection(), None);
        editor.select(Some(copy));
        assert_eq!(editor.selected_asset(), None);
    }
}
