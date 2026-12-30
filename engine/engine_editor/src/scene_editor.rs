use std::{
    collections::{HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use engine_animation::Animators;
use engine_audio::{Audio, AudioOutput, OutputSettings, VoiceId};
use engine_core::FrameRate;
use engine_physics::{Physics, Physics2D, Physics2DConfig, PhysicsConfig};
use engine_project::{
    ProjectError,
    assets::{MATERIAL_EXTENSION, unused_path, write_text},
    sections::{
        AudioSettings, GraphicsSettings, InputSettings, MixerSettings, Physics2DSettings,
        PhysicsSettings, PlayerSettings, PresetSettings, SpeakerMode, TimeSettings,
    },
};
use engine_scene::{
    ComponentRegistry, ObjectCopy, ObjectId, Scene, SceneFile, SceneSnapshot, SnapshotCache,
    assets::{Assets, RuntimeMaterials, SortingLayers},
    bevy_ecs::schedule::Schedule,
    components::{ShadowQuality, Time},
    engine_assets::{
        AssetId, AssetLibrary, MaterialData, ModelSettings, TextureSettings,
        animation::ClipReference,
    },
    glam::{Mat4, Vec2, Vec3},
    input::EventSystem,
    models,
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
use serde::Serialize;
use serde_json::Value;

use crate::{
    AnimationSession,
    prefab_stage::{PrefabStage, file_name, move_path},
};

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
    pub physics_2d: Physics2DSettings,
    pub graphics: GraphicsSettings,
    pub audio: AudioSettings,
    pub mixer: MixerSettings,
    /// The names of the layers, in the order of their numbers.
    pub layers: Vec<String>,
    pub sorting_layers: Vec<String>,
    pub presets: PresetSettings,
}

/// How much work physics is in the running game, 3D and 2D together.
#[derive(Clone, Copy, Debug, Default)]
pub struct PhysicsStats {
    /// The time that the last fixed step took.
    pub step_time: Duration,
    /// The number of objects that move or could start to move.
    pub active_bodies: usize,
}

/// Something that Undo goes back to.
pub(crate) enum UndoStep {
    Scene(SceneSnapshot),
    /// The contents of a file in the project, such as an animation clip.
    File {
        path: PathBuf,
        contents: String,
    },
}

/// The open scene and everything the editor knows about it: the selection, undo
/// steps, the file and whether the game is running.
///
/// Undo works by comparing the scene with a copy of it whenever the user has
/// finished an action. Tools only have to change the scene.
pub struct SceneEditor {
    pub(crate) scene: Scene,
    pub(crate) path: Option<PathBuf>,
    /// The one selected last is at the end. Some may not exist any more.
    pub(crate) selection: Vec<ObjectId>,
    /// Files in the project. Never together with objects.
    pub(crate) selected_assets: Vec<PathBuf>,
    /// An animation in the selected model. Only valid while this model is selected.
    selected_clip: Option<ClipReference>,
    /// Copied objects and where they were in the world.
    clipboard: Vec<(ObjectCopy, Mat4)>,

    pub(crate) undo: VecDeque<UndoStep>,
    pub(crate) redo: Vec<UndoStep>,
    /// The scene as of the last recorded change.
    pub(crate) recorded: SceneSnapshot,
    pub(crate) snapshot_cache: SnapshotCache,
    pub(crate) recorded_revision: u64,
    pub(crate) saved: SceneSnapshot,
    pub(crate) dirty: bool,

    schedule: Schedule,
    pub(crate) state: PlayState,
    before_play: Option<SceneSnapshot>,
    /// While a prefab is open for editing.
    pub(crate) stage: Option<PrefabStage>,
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
    /// The clip in the Animation window.
    pub(crate) animation: Option<AnimationSession>,
    audio: AudioOutput,
    /// The sound that the user listens to in the Inspector.
    sound_preview: Option<(AssetId, VoiceId)>,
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
            selected_assets: Vec::new(),
            selected_clip: None,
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
            stage: None,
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
            animation: None,
            audio: AudioOutput::default(),
            sound_preview: None,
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
        Self::scene_name(self.path.as_deref())
    }

    pub(crate) fn scene_name(path: Option<&Path>) -> String {
        path.and_then(Path::file_stem).map_or_else(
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
        let waiting = self.stage.as_mut().map(|stage| &mut stage.waiting.path);
        for path in [Some(&mut self.path), waiting].into_iter().flatten() {
            move_path(path, from, to);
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
        self.selected_assets.clear();
        self.selection = object.into_iter().collect();
    }

    /// Selects only these objects. The last one becomes the [`selection`](Self::selection).
    pub fn select_all(&mut self, objects: Vec<ObjectId>) {
        self.selected_assets.clear();
        self.selection = objects;
    }

    /// Adds objects to the selection.
    pub fn select_more(&mut self, objects: impl IntoIterator<Item = ObjectId>) {
        self.selected_assets.clear();
        let mut known: HashSet<_> = self.selection.iter().copied().collect();
        let new = objects.into_iter().filter(|id| known.insert(*id));
        self.selection.extend(new);
    }

    /// Adds an object to the selection, or removes it if it is selected.
    pub fn toggle_selection(&mut self, object: ObjectId) {
        self.selected_assets.clear();
        if self.is_selected(object) {
            self.selection.retain(|id| *id != object);
        } else {
            self.selection.push(object);
        }
    }

    /// The file whose settings the Inspector shows. `None` if several are selected.
    pub fn selected_asset(&self) -> Option<&Path> {
        match self.selected_assets.as_slice() {
            [path] => Some(path),
            _ => None,
        }
    }

    /// The selected files. The one selected last is at the end.
    pub fn selected_assets(&self) -> &[PathBuf] {
        &self.selected_assets
    }

    /// Selects a file instead of objects.
    pub fn select_asset(&mut self, path: Option<PathBuf>) {
        self.select_assets(path.into_iter().collect());
    }

    /// Selects files instead of objects.
    pub fn select_assets(&mut self, paths: Vec<PathBuf>) {
        if !paths.is_empty() {
            self.selection.clear();
        }
        self.selected_assets = paths;
        self.selected_clip = None;
    }

    /// The selected animation of a model. The model is the [`selected_asset`](
    /// Self::selected_asset) then.
    pub fn selected_clip(&self) -> Option<ClipReference> {
        let clip = self.selected_clip?;
        let model = self.assets().model(clip.asset)?;
        (self.selected_asset() == Some(&model.path)).then_some(clip)
    }

    /// Selects an animation of a model instead of objects.
    pub fn select_clip(&mut self, clip: ClipReference) {
        let path = self
            .assets()
            .model(clip.asset)
            .map(|model| model.path.clone());
        self.select_asset(path);
        self.selected_clip = Some(clip);
    }

    /// Creates an object and selects it.
    pub fn create(&mut self, template: ObjectTemplate, parent: Option<ObjectId>) -> ObjectId {
        let id = template.create(&mut self.scene, parent);
        self.use_default_presets(id);
        self.select(Some(id));
        id
    }

    pub fn delete_selection(&mut self) {
        for id in self.selected_roots() {
            if self.is_stage_object(id) {
                log::warn!("a prefab always has one object at the top, which cannot be deleted");
                continue;
            }
            self.scene.remove(id);
        }
        self.select(None);
    }

    /// The copy of one object is placed after it, copies of several at the end.
    pub fn duplicate_selection(&mut self) {
        if self.selected().iter().any(|id| self.is_stage_object(*id)) {
            log::warn!("a prefab can have only one object at the top");
            return;
        }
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
        for (copy, matrix) in &self.clipboard.clone() {
            if copy
                .prefabs()
                .into_iter()
                .any(|p| self.would_contain_itself(p))
            {
                continue;
            }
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
            && let Some(step) = self.undo.pop_back()
        {
            let opposite = self.go_to(step);
            self.redo.extend(opposite);
        }
    }

    pub fn redo(&mut self) {
        self.record_changes();
        if self.can_redo()
            && let Some(step) = self.redo.pop()
        {
            let opposite = self.go_to(step);
            self.undo.extend(opposite);
        }
    }

    /// Returns the step that leads back.
    fn go_to(&mut self, step: UndoStep) -> Option<UndoStep> {
        match step {
            UndoStep::Scene(snapshot) => {
                let snapshot = self.scene.update_snapshot(&snapshot);
                let current = UndoStep::Scene(self.recorded.clone());
                self.restore_changes(snapshot);
                Some(current)
            }
            UndoStep::File { path, contents } => {
                // Without the file there is nothing to go back to.
                let current = fs::read_to_string(&path).ok()?;
                if let Err(error) = write_text(&path, &contents) {
                    log::error!("could not undo the change: {error}");
                }
                self.import_changes();
                Some(UndoStep::File {
                    path,
                    contents: current,
                })
            }
        }
    }

    fn add_undo_step(&mut self, step: UndoStep) {
        self.undo.push_back(step);
        if self.undo.len() > MAX_UNDO_STEPS {
            self.undo.pop_front();
        }
        self.redo.clear();
    }

    /// Writes an animation clip, controller or preset. If the file exists, the change can be
    /// undone.
    pub fn write_file(
        &mut self,
        path: &Path,
        contents: &impl Serialize,
    ) -> Result<AssetId, ProjectError> {
        let old = fs::read_to_string(path).ok();
        let mut assets = self.scene.world_mut().resource_mut::<Assets>();
        let id = assets.write_asset(path, contents)?;
        if let Some(contents) = old
            && fs::read_to_string(path).is_ok_and(|new| new != contents)
        {
            // Changes of the scene that were made before come first.
            self.record_scene();
            let path = path.to_owned();
            self.add_undo_step(UndoStep::File { path, contents });
        }
        Ok(id)
    }

    /// Makes the changes since the last call one undo step. Call when the user is
    /// not in the middle of an action such as dragging or typing.
    pub(crate) fn record_changes(&mut self) {
        self.hide_animation();
        self.record_scene();
        self.save_animation();
    }

    fn record_scene(&mut self) {
        if self.state != PlayState::Stopped || self.scene.revision() == self.recorded_revision {
            return;
        }
        self.keep_one_root();
        self.recorded_revision = self.scene.revision();
        let snapshot = self.scene.snapshot_changes(&mut self.snapshot_cache);
        if snapshot == self.recorded {
            return;
        }
        let previous = std::mem::replace(&mut self.recorded, snapshot);
        self.add_undo_step(UndoStep::Scene(previous));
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
        self.stage = None;
        self.scene.clear();
        default_scene(&mut self.scene);
        self.start_history(path);
    }

    /// Changes nothing if the file cannot be read.
    pub(crate) fn open(&mut self, path: &Path) -> Result<(), ProjectError> {
        let file = SceneFile::read(path)?;
        self.stop();
        self.stage = None;
        self.scene.load(&file);
        self.start_history(Some(path.to_owned()));
        Ok(())
    }

    /// Stops the game first, because its changes must not be saved.
    pub(crate) fn save(&mut self, path: &Path) -> Result<(), ProjectError> {
        self.stop();
        self.record_changes();
        match self.stage.as_ref().map(|stage| stage.root) {
            Some(root) => self.write_prefab(path, root)?,
            None => self.scene.to_file().write(path)?,
        }
        self.path = Some(path.to_owned());
        self.saved = self.recorded.clone();
        self.dirty = false;
        Ok(())
    }

    pub(crate) fn start_history(&mut self, path: Option<PathBuf>) {
        self.close_animation();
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
        let world = self.scene.world_mut();
        let fixed_delta = self.settings.time.fixed_timestep.max(MIN_FIXED_DELTA) as f32;
        let listeners = self.scripting.listeners();
        let config = PhysicsConfig::new(&self.settings.physics);
        Physics::start(world, config, fixed_delta, listeners.clone());
        let config = Physics2DConfig::new(&self.settings.physics_2d);
        Physics2D::start(world, config, fixed_delta, listeners);
        UiState::start(self.scene.world_mut());
        Animators::start(&mut self.scene, self.scripting.defaults());
        let volume = self.settings.audio.master_volume as f32;
        Audio::start(
            self.scene.world_mut(),
            self.audio.mixer.clone(),
            volume,
            self.settings.mixer.clone(),
        );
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
        Physics2D::stop(self.scene.world_mut());
        UiState::stop(self.scene.world_mut());
        Animators::stop(self.scene.world_mut());
        Audio::stop(self.scene.world_mut());
        self.scene
            .world_mut()
            .resource_mut::<RuntimeMaterials>()
            .clear();
        self.physics_stats = PhysicsStats::default();
        self.state = PlayState::Stopped;
        if let Some(snapshot) = self.before_play.take() {
            let snapshot = self.scene.update_snapshot(&snapshot);
            self.restore(snapshot);
            // Files may have changed while the game was paused.
            self.update_prefabs();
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
    /// fixed steps of scripts and physics that are due, then Update of scripts, then systems,
    /// then animations, then LateUpdate of scripts. `unscaled_delta` is in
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
        Physics2D::show(self.scene.world_mut(), fraction);

        self.scripting.update(&mut self.scene);
        self.schedule.run(self.scene.world_mut());
        let world = self.scene.world_mut();
        let output = Animators::update(world, delta as f32, unscaled_delta as f32);
        self.scripting.send_animations(&mut self.scene, &output);
        self.scripting.late_update(&mut self.scene);
        Audio::update(&mut self.scene);
        let shown = if self.selection.len() <= MAX_SHOWN_SCRIPTS {
            self.selected()
        } else {
            self.selection().into_iter().collect()
        };
        for id in shown {
            self.scripting.save_values(&mut self.scene, id);
        }
    }

    /// Keeps the speakers supplied. Returns whether the user listens to a sound in the
    /// Inspector, which shows where it is.
    pub(crate) fn update_audio(&mut self) -> bool {
        let settings = &self.settings.audio;
        if let Some(mut audio) = self.scene.world_mut().get_resource_mut::<Audio>() {
            audio.set_volume(settings.master_volume as f32);
            audio.set_groups(&self.settings.mixer);
        }
        if self.state == PlayState::Paused {
            self.audio.mixer.lock().is_paused = true;
        }
        self.audio.update(OutputSettings {
            rate: settings.sample_rate,
            is_mono: settings.speaker_mode == SpeakerMode::Mono,
        });
        if let Some((_, voice)) = self.sound_preview
            && !self.audio.mixer.lock().is_active(voice)
        {
            self.sound_preview = None;
        }
        self.sound_preview.is_some()
    }

    /// How loud the groups of the Audio Mixer are at the moment, for the left and the right
    /// ear. 1 is as loud as possible.
    pub fn mixer_levels(&self) -> Vec<[f32; 2]> {
        self.audio.mixer.lock().levels()
    }

    /// The names of the groups in the Audio Mixer.
    pub fn mixer_groups(&self) -> Vec<String> {
        let groups = self.settings.mixer.groups.iter();
        groups.map(|group| group.name.clone()).collect()
    }

    /// Lets the user listen to a sound, instead of the one before. `None` for silence.
    pub fn preview_sound(&mut self, clip: Option<AssetId>) {
        if let Some((_, voice)) = self.sound_preview.take() {
            self.audio.mixer.lock().stop(voice);
        }
        let clip = clip.and_then(|clip| self.assets().audio(clip)).cloned();
        self.sound_preview = clip.map(|clip| {
            let id = clip.id;
            (id, self.audio.mixer.lock().play_preview(clip))
        });
    }

    /// Where the user is in a sound, in seconds. `None` if it is not being listened to.
    pub fn sound_preview(&self, clip: AssetId) -> Option<f32> {
        let (_, voice) = self.sound_preview.filter(|(id, _)| *id == clip)?;
        Some(self.audio.mixer.lock().time(voice).unwrap_or(0.0))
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
        if let Some(mut physics) = world.get_resource_mut::<Physics2D>() {
            physics.configure(Physics2DConfig::new(&self.settings.physics_2d), delta);
        }
        // Without scripts nobody sees where objects are between two steps.
        let has_scripts = self.scripting.is_running();
        if count > 0 && has_scripts {
            Physics::hide_interpolation(world);
            Physics2D::hide_interpolation(world);
        }
        let start = Instant::now();
        for _ in 0..count {
            self.scripting.fixed_update(&mut self.scene);
            let output = Animators::fixed_update(self.scene.world_mut(), delta);
            self.scripting.send_animations(&mut self.scene, &output);
            let step_start = Instant::now();
            let world = self.scene.world_mut();
            let mut messages = Physics::step(world, has_scripts);
            messages.append(&mut Physics2D::step(world, has_scripts));
            self.physics_stats.step_time = step_start.elapsed();
            self.scripting.send_collisions(&mut self.scene, &messages);
            if start.elapsed() > MAX_FIXED_TIME {
                break;
            }
        }
        let world = self.scene.world();
        let bodies = world
            .get_resource::<Physics>()
            .map_or(0, Physics::active_bodies);
        let bodies_2d = world
            .get_resource::<Physics2D>()
            .map_or(0, Physics2D::active_bodies);
        self.physics_stats.active_bodies = bodies + bodies_2d;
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
        let resolution = settings.graphics.shadows.resolution();
        let shadows = ShadowQuality {
            distance: resolution.map_or(0.0, |_| settings.graphics.shadow_distance),
            resolution: resolution.unwrap_or(1),
        };
        self.scene.world_mut().insert_resource(shadows);
        self.settings = settings;
        self.update_import_presets();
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

    /// Changes how a model is imported, and saves that.
    pub fn set_model_settings(
        &mut self,
        path: &Path,
        settings: ModelSettings,
    ) -> Result<(), ProjectError> {
        let mut assets = self.scene.world_mut().resource_mut::<Assets>();
        assets.set_model_settings(path, settings)
    }

    /// Changes a material without saving it, for example while a value is dragged.
    pub fn set_material(&mut self, path: &Path, data: MaterialData) {
        let mut assets = self.scene.world_mut().resource_mut::<Assets>();
        assets.set_material(path, data);
    }

    /// Writes a changed material to its file.
    pub fn save_material(&mut self, path: &Path) -> Result<(), ProjectError> {
        let mut assets = self.scene.world_mut().resource_mut::<Assets>();
        assets.save_material(path)
    }

    /// Makes a file with a material and returns its id.
    pub fn create_material(
        &mut self,
        path: &Path,
        data: MaterialData,
    ) -> Result<AssetId, ProjectError> {
        let mut assets = self.scene.world_mut().resource_mut::<Assets>();
        assets.create_material(path, data)
    }

    /// Writes the materials in a model to files next to it, which the model uses from now
    /// on. Those that were replaced already stay as they are.
    pub fn extract_materials(&mut self, path: &Path) -> Result<(), ProjectError> {
        let Some(model) = self.assets().model_at(path).cloned() else {
            return Ok(());
        };
        let Ok(data) = model.data() else {
            return Ok(());
        };
        let folder = path.parent().unwrap_or(path);
        let mut settings = model.settings.clone();
        for material in &data.materials {
            let name = &material.asset.name;
            let is_replaced = |id: &AssetId| self.assets().material(*id, 0).is_some();
            if settings.materials.get(name).is_some_and(is_replaced) {
                continue;
            }
            let file = file_name(name, "Material");
            let file = unused_path(folder, &file, Some(MATERIAL_EXTENSION));
            let id = self.create_material(&file, material.asset.data.clone())?;
            settings.materials.insert(name.clone(), id);
        }
        self.set_model_settings(path, settings)
    }

    /// Creates the objects of a model and selects them. Reports problems in the log.
    pub fn create_model(&mut self, model: AssetId, parent: Option<ObjectId>) -> Option<ObjectId> {
        match models::create(&mut self.scene, model, parent) {
            Ok(id) => {
                self.select(Some(id));
                Some(id)
            }
            // The library has reported why the file cannot be read.
            Err(error) => {
                log::error!("could not use the model: {error}");
                None
            }
        }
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
            self.update_prefabs();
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
        self.selected_assets.clear();
        self.stage = None;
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
        self.use_default_script_values(id, class);
        for required in requires {
            if self.scene.registry().get(&required).is_some() {
                if !self.scene.has_component(id, &required) {
                    self.add_component(id, &required);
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
    use engine_project::{Project, assets, sections::DefaultPreset};
    use engine_scene::{
        bevy_ecs::system::{Query, Res},
        components::{MeshRenderer, Transform},
        engine_assets::animation::{AnimationClip, Property},
        templates::UiTemplate,
        ui::{Button, Image, Toggle},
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

    /// A project with an empty `Assets` folder, which is removed at the end.
    struct TestProject(PathBuf);

    impl TestProject {
        fn open(editor: &mut SceneEditor, name: &str) -> Self {
            let name = format!("engine_editor_{name}_{}", std::process::id());
            let root = std::env::temp_dir().join(name);
            let assets = root.join("Assets");
            fs::create_dir_all(&assets).unwrap();
            let library = AssetLibrary::open(assets);
            editor
                .scene_mut()
                .world_mut()
                .insert_resource(Assets::new(library));
            Self(root)
        }

        fn path(&self, name: &str) -> PathBuf {
            self.0.join("Assets").join(name)
        }
    }

    impl Drop for TestProject {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn clips_open_on_the_object_that_plays_them() {
        let mut editor = editor();
        let _project = TestProject::open(&mut editor, "open_clip");
        let object = editor.create(ObjectTemplate::Empty, None);
        let clip = AnimationClip::default();
        let used = editor.create_clip(object, "Used", &clip).unwrap();
        let unused = editor.create_clip_file("Unused", &clip).unwrap();
        // As after a click on the file.
        editor.select(None);
        assert_eq!(editor.open_clip(used), Some(object));
        let session = editor.animation().unwrap();
        assert_eq!((session.root(), session.reference()), (Some(object), used));

        // Can be edited without an object.
        assert_eq!(editor.open_clip(unused), None);
        let session = editor.animation_mut().unwrap();
        assert_eq!((session.root(), session.reference()), (None, unused));
        assert!(session.is_editable());
        session.is_previewing = true;
        session.edit(|clip| {
            let target = Property::new("", "engine.transform", "position.x");
            clip.curve_mut(&target).set(1.0, 2.0);
        });
        editor.show_animation();
        editor.hide_animation();
        editor.close_animation();
        assert_eq!(editor.assets().clip(unused).unwrap().length, 1.0);
    }

    #[test]
    fn clips_of_models_show_their_keys() {
        let mut editor = editor();
        let assets = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test_projects/animation/animations/Assets");
        let library = AssetLibrary::open(assets.clone());
        let model = library.model_at(&assets.join("Models/Figure.glb")).unwrap();
        let clip = ClipReference {
            asset: model.id,
            clip: model.data().unwrap().clips[0].id,
        };
        editor
            .scene_mut()
            .world_mut()
            .insert_resource(Assets::new(library));
        editor.select_clip(clip);
        assert_eq!(editor.selected_clip(), Some(clip));
        editor.open_clip(clip);
        let session = editor.animation().unwrap();
        assert!(!session.is_editable());
        assert!(!session.clip().curves.is_empty());
        // The model itself is something else.
        let path = editor.selected_asset().map(Path::to_owned);
        editor.select_asset(path);
        assert_eq!(editor.selected_clip(), None);
    }

    #[test]
    fn animators_play_the_copy_of_a_clip_in_a_model() {
        let mut editor = editor();
        let project = TestProject::open(&mut editor, "copy_clip");
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test_projects/animation/animations/Assets/Models/Figure.glb");
        let path = project.path("Figure.glb");
        fs::copy(source, &path).unwrap();
        let library = AssetLibrary::open(project.path(""));
        editor
            .scene_mut()
            .world_mut()
            .insert_resource(Assets::new(library));
        let model = editor.assets().model_at(&path).unwrap();
        let clip = ClipReference {
            asset: model.id,
            clip: model.data().unwrap().clips[0].id,
        };
        let object = editor.create(ObjectTemplate::Empty, None);
        editor.add_clip(object, clip).unwrap();

        editor.select_clip(clip);
        editor.copy_model_clip(clip).unwrap();
        let session = editor.animation().unwrap();
        assert!(session.is_editable());
        assert_eq!(session.root(), Some(object));
        let copy = session.reference();
        assert_eq!(editor.clips_of(object), [copy]);
        let path = editor.assets().clip(copy).unwrap().path.clone();
        assert_eq!(editor.selected_asset(), path.as_deref());
    }

    #[test]
    fn changes_become_keys_while_recording() {
        let mut editor = editor();
        let project = TestProject::open(&mut editor, "recording");
        let path = project.path("Move.anim");
        let clip = editor.write_file(&path, &AnimationClip::default()).unwrap();
        let root = editor.create(ObjectTemplate::Empty, None);
        let arm = editor.create(ObjectTemplate::Empty, Some(root));
        editor.scene_mut().set_name(arm, "Arm");
        set_x(&mut editor, arm, 2.0);
        editor.record_changes();
        let steps = editor.undo.len();

        let clip = ClipReference {
            asset: clip,
            clip: 0,
        };
        editor.open_animation(root, clip);
        let session = editor.animation_mut().unwrap();
        (session.time, session.is_previewing, session.is_recording) = (1.0, true, true);
        editor.show_animation();
        // As a window would do it.
        set_x(&mut editor, arm, 5.0);
        editor.hide_animation();
        assert_eq!(x(&editor, arm), 2.0);
        editor.record_changes();
        // The scene is as before, and the file is one step.
        assert_eq!(editor.undo.len(), steps + 1);
        let keys = |editor: &SceneEditor| {
            let clip = editor.assets().clip(clip).unwrap().clone();
            let curves = clip.clip.curves.iter();
            let keys = curves.map(|c| (c.target.path.clone(), c.curve.at(0.0), c.curve.at(1.0)));
            keys.collect::<Vec<_>>()
        };
        assert_eq!(keys(&editor), [("Arm".to_owned(), 2.0, 5.0)]);
        editor.show_animation();
        assert_eq!(x(&editor, arm), 5.0);
        editor.hide_animation();

        // Without recording, the user changes the object itself.
        editor.animation_mut().unwrap().is_recording = false;
        editor.show_animation();
        set_x(&mut editor, arm, 7.0);
        editor.record_changes();
        assert_eq!(x(&editor, arm), 7.0);
        assert!(!editor.animation().unwrap().is_previewing);

        editor.undo();
        assert_eq!(x(&editor, arm), 2.0);
        editor.undo();
        assert!(keys(&editor).is_empty());
        editor.show_animation();
        assert!(editor.animation().unwrap().clip().is_empty());
        editor.redo();
        assert_eq!(keys(&editor).len(), 1);
    }

    #[test]
    fn new_objects_use_the_presets_of_the_project() {
        let mut editor = editor();
        let project = TestProject::open(&mut editor, "presets");
        let button = editor.create(ObjectTemplate::Ui(UiTemplate::Button), None);
        editor
            .scene_mut()
            .edit_component(button, |button: &mut Button| button.fade_duration = 3.0);
        let mut preset = editor.preset_of(button, "engine.button").unwrap();
        let folder = project.path("");
        let path = editor
            .create_preset(&folder, "Slow Button", &preset)
            .unwrap();
        let slow = editor.assets().preset_at(&path).unwrap().id;
        // For images of buttons only.
        preset.target = "engine.image".to_owned();
        preset.values = serde_json::json!({"color": {"r": 1.0, "g": 0.0, "b": 0.0, "a": 1.0}});
        let path = editor.create_preset(&folder, "Red", &preset).unwrap();
        let red = editor.assets().preset_at(&path).unwrap().id;
        let mut settings = GameSettings::default();
        for (target, filter, preset) in [
            ("engine.button", "", slow),
            ("engine.image", "button", red),
            ("engine.sprite_renderer", "", red),
        ] {
            let filter = filter.to_owned();
            let preset = DefaultPreset { filter, preset };
            settings
                .presets
                .defaults
                .insert(target.to_owned(), vec![preset]);
        }
        editor.set_settings(settings);

        let button = editor.create(ObjectTemplate::Ui(UiTemplate::Button), None);
        let panel = editor.create(ObjectTemplate::Ui(UiTemplate::Panel), None);
        let color = |id| editor.scene().component::<Image>(id).unwrap().color;
        assert_eq!((color(button).g, color(panel).g), (0.0, 1.0));
        let scene = editor.scene();
        assert_eq!(
            scene.component::<Button>(button).unwrap().fade_duration,
            3.0
        );
        // Also for components that are added or reset, but not one for something else.
        let id = editor.create(ObjectTemplate::Empty, None);
        editor.add_component(id, "engine.button");
        editor.add_component(id, "engine.sprite_renderer");
        let scene = editor.scene();
        assert_eq!(scene.component::<Button>(id).unwrap().fade_duration, 3.0);
        assert!(scene.has_component(id, "engine.sprite_renderer"));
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
            for model in assets.models() {
                assert!(model.data().is_ok(), "{}: {}", folder.display(), model.id);
            }
            let files = assets.all_input_actions().len();
            assert_eq!(read_input_actions(&assets).len(), files);
            let scenes = assets::list(&project.assets_folder().join("Scenes")).unwrap();
            for scene in scenes.iter().filter(|entry| entry.is_scene()) {
                let mut editor = editor();
                editor.open(&scene.path).unwrap();
                let scene = editor.scene();
                for id in scene.descendants(None) {
                    assert!(scene.unused_components(id).is_empty(), "{id:?}");
                    if let Some(renderer) = scene.component::<MeshRenderer>(id) {
                        let mesh = renderer.mesh;
                        assert!(assets.mesh(mesh.asset, mesh.mesh).is_some(), "{id:?}");
                    }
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
    fn sprites_fall_while_playing() {
        let mut editor = editor();
        let ground = editor.create(ObjectTemplate::StaticSprite, None);
        let id = editor.create(ObjectTemplate::DynamicSprite, None);
        let place = |editor: &mut SceneEditor, id, y| {
            let edit = |t: &mut Transform| t.position.y = y;
            editor.scene_mut().edit_component(id, edit);
        };
        place(&mut editor, ground, -10.0);
        place(&mut editor, id, 0.0);
        editor.play();
        let start = Instant::now();
        for frame in 0..=100 {
            editor.update(start + Duration::from_millis(10) * frame);
        }
        let y = |editor: &SceneEditor, id| editor.scene().world_matrix(id).w_axis.y;
        assert!((y(&editor, id) + 4.905).abs() < 0.2, "{}", y(&editor, id));
        assert_eq!(y(&editor, ground), -10.0);
        assert_eq!(editor.physics_stats().active_bodies, 1);
        editor.stop();
        assert_eq!(y(&editor, id), 0.0);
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
