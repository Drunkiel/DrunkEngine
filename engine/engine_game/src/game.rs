use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use engine_animation::{Animators, Ik};
use engine_audio::{Audio, AudioOutput, OutputSettings, SharedMixer};
use engine_physics::{Physics, Physics2D, Physics2DConfig, PhysicsConfig};
use engine_project::sections::SpeakerMode;
use engine_scene::{
    Scene, SceneFile,
    assets::{Assets, RuntimeMaterials, SortingLayers},
    bevy_ecs::schedule::Schedule,
    components::{ShadowQuality, Time},
    glam::Vec2,
    input::EventSystem,
    render::game_camera,
    ui::events::{self, PointerButton, TextEvent, UiInput, UiMessage, UiState},
};
use engine_scripting::{
    ActiveScene, Application, Frame, Scripting,
    engine_input::{KeySet, key_number},
    read_input_actions,
};

use crate::{GameSettings, animation, input::WindowInput};

/// Shorter steps in seconds would make a frame take forever.
const MIN_FIXED_DELTA: f64 = 0.001;

/// If the fixed steps of one frame take longer than this, the rest of them is left
/// out. The game then runs slower than it should. Otherwise every frame would have to
/// catch up on more steps than the one before, until nothing moves any more.
const MAX_FIXED_TIME: Duration = Duration::from_millis(50);

/// Until the size of the window is known.
const DEFAULT_SCREEN_SIZE: Vec2 = Vec2::new(1920.0, 1080.0);

/// How much work physics is in the running game, 3D and 2D together.
#[derive(Clone, Copy, Debug, Default)]
pub struct PhysicsStats {
    /// The time that the last fixed step took.
    pub step_time: Duration,
    /// The number of objects that move or could start to move.
    pub active_bodies: usize,
}

/// What scripts asked for in a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameOutcome {
    /// Another scene is open now.
    pub has_changed_scene: bool,
    pub wants_to_quit: bool,
}

/// Everything besides the scene that a game needs to run.
pub struct Game {
    schedule: Schedule,
    pub scripting: Scripting,
    settings: GameSettings,
    /// Time of the game that FixedUpdate has not covered yet.
    fixed_rest: f64,
    physics_stats: PhysicsStats,
    /// The size of the picture of the game in pixels.
    screen_size: Vec2,
    /// What was written since the last frame.
    text: Vec<TextEvent>,
    audio: AudioOutput,
    /// Whether the game runs in the editor.
    is_editor: bool,
}

impl Game {
    /// `schedule` contains the systems that run in every frame.
    pub fn new(schedule: Schedule, is_editor: bool) -> Self {
        Self {
            schedule,
            scripting: Scripting::default(),
            settings: GameSettings::default(),
            fixed_rest: 0.0,
            physics_stats: PhysicsStats::default(),
            screen_size: DEFAULT_SCREEN_SIZE,
            text: Vec::new(),
            audio: AudioOutput::default(),
            is_editor,
        }
    }

    pub fn settings(&self) -> &GameSettings {
        &self.settings
    }

    pub fn set_settings(&mut self, scene: &mut Scene, settings: GameSettings) {
        let layers = SortingLayers(settings.sorting_layers.clone());
        if scene.world().get_resource() != Some(&layers) {
            scene.world_mut().insert_resource(layers);
        }
        let resolution = settings.graphics.shadows.resolution();
        let shadows = ShadowQuality {
            distance: resolution.map_or(0.0, |_| settings.graphics.shadow_distance),
            resolution: resolution.unwrap_or(1),
        };
        scene.world_mut().insert_resource(shadows);
        self.settings = settings;
    }

    /// The size of the screen of the game in pixels, for canvases on it.
    pub fn screen_size(&self) -> Vec2 {
        self.screen_size
    }

    pub fn set_screen_size(&mut self, size: Vec2) {
        self.screen_size = size.max(Vec2::ONE);
    }

    /// Adds what happened in the window of the game, which has the focus.
    pub fn add_input(&mut self, input: WindowInput) {
        self.scripting.input.add(input.frame);
        self.text.extend(input.text);
    }

    /// Call when the window loses the focus: nothing stays pressed.
    pub fn release_input(&mut self) {
        self.scripting.input.release_all();
        self.text.clear();
    }

    /// The text that the player has copied in the last frame, for the clipboard.
    pub fn take_copied_text(scene: &mut Scene) -> Option<String> {
        let state = scene.world_mut().get_resource_mut::<UiState>();
        state.and_then(|mut state| state.take_copied())
    }

    /// Zero while no game is running.
    pub fn physics_stats(&self) -> PhysicsStats {
        self.physics_stats
    }

    /// `path` is the file of the scene.
    pub fn start(&mut self, scene: &mut Scene, path: Option<&Path>) {
        let scale = self.settings.time.time_scale;
        scene.world_mut().insert_resource(Time {
            scale,
            ..Time::default()
        });
        let volume = self.settings.audio.master_volume as f32;
        Audio::start(
            scene.world_mut(),
            self.audio.mixer.clone(),
            volume,
            self.settings.mixer.clone(),
        );
        self.start_world(scene);
        self.text.clear();
        let actions = read_input_actions(scene.world().resource::<Assets>());
        self.scripting.input.start(actions);
        let player = &self.settings.player;
        self.scripting.set_application(&Application {
            company: player.company_name.clone(),
            product: player.product_name.clone(),
            version: player.version.clone(),
            is_editor: self.is_editor,
        });
        self.scripting.set_layers(&self.settings.layers);
        let active = path.map(|path| self.active_scene(scene, path));
        self.scripting
            .set_scenes(&self.settings.scenes, active.unwrap_or_default());
        self.scripting.start(scale);
    }

    /// Makes physics and the like ready for the objects of a new scene.
    fn start_world(&mut self, scene: &mut Scene) {
        self.fixed_rest = 0.0;
        let world = scene.world_mut();
        let fixed_delta = self.settings.time.fixed_timestep.max(MIN_FIXED_DELTA) as f32;
        let listeners = self.scripting.listeners();
        let config = PhysicsConfig::new(&self.settings.physics);
        Physics::start(world, config, fixed_delta, listeners.clone());
        let config = Physics2DConfig::new(&self.settings.physics_2d);
        Physics2D::start(world, config, fixed_delta, listeners);
        UiState::start(world);
        Animators::start(scene, self.scripting.defaults());
    }

    fn stop_world(&mut self, scene: &mut Scene) {
        let world = scene.world_mut();
        Physics::stop(world);
        Physics2D::stop(world);
        UiState::stop(world);
        Animators::stop(world);
        world.resource_mut::<RuntimeMaterials>().clear();
        self.physics_stats = PhysicsStats::default();
    }

    /// Leaves the scene as it is.
    pub fn stop(&mut self, scene: &mut Scene) {
        self.scripting.stop(scene);
        self.stop_world(scene);
        Audio::stop(scene.world_mut());
    }

    fn active_scene(&self, scene: &Scene, path: &Path) -> ActiveScene {
        let assets = scene.world().resource::<Assets>();
        let path = assets.root().and_then(|root| path.strip_prefix(root).ok());
        let parts = path.into_iter().flat_map(Path::components);
        let parts: Vec<_> = parts
            .map(|part| part.as_os_str().to_string_lossy())
            .collect();
        let path = parts.join("/");
        let mut scenes = self.settings.scenes.iter();
        ActiveScene {
            index: scenes.position(|scene| scene.path == path),
            path,
        }
    }

    /// The file of a scene that scripts can open.
    pub fn scene_path(&self, scene: &Scene, index: usize) -> Option<PathBuf> {
        let assets = scene.world().resource::<Assets>();
        Some(assets.root()?.join(&self.settings.scenes.get(index)?.path))
    }

    /// Opens the scene that scripts asked for. Returns whether there is a new one.
    fn change_scene(&mut self, scene: &mut Scene) -> bool {
        let Some(index) = self.scripting.take_scene_request() else {
            return false;
        };
        let Some(path) = self.scene_path(scene, index) else {
            return false;
        };
        let file = match SceneFile::read(&path) {
            Ok(file) => file,
            Err(error) => {
                log::error!("could not open the scene: {error}");
                return false;
            }
        };
        self.scripting.leave_scene(scene);
        self.stop_world(scene);
        // The volume and the changes in the mixer stay.
        Audio::stop_sounds(scene.world_mut());
        scene.load(&file);
        self.start_world(scene);
        let active = self.active_scene(scene, &path);
        self.scripting.set_scenes(&self.settings.scenes, active);
        true
    }

    /// The sounds that are playing.
    pub fn mixer(&self) -> &SharedMixer {
        &self.audio.mixer
    }

    /// Keeps the speakers supplied. Call in every frame, also while no game is running.
    pub fn update_audio(&mut self, scene: &mut Scene, is_paused: bool) {
        let settings = &self.settings.audio;
        if let Some(mut audio) = scene.world_mut().get_resource_mut::<Audio>() {
            audio.set_volume(settings.master_volume as f32);
            audio.set_groups(&self.settings.mixer);
        }
        if is_paused {
            self.audio.mixer.lock().is_paused = true;
        }
        self.audio.update(OutputSettings {
            rate: settings.sample_rate,
            is_mono: settings.speaker_mode == SpeakerMode::Mono,
        });
    }

    /// Reads the input of the player, lets user interfaces react to it, then runs the
    /// fixed steps of scripts and physics that are due, then Update of scripts, then systems,
    /// then animations with root motion and inverse kinematics, then LateUpdate of scripts. `unscaled_delta` is in
    /// seconds.
    pub fn run_frame(&mut self, scene: &mut Scene, unscaled_delta: f64) -> FrameOutcome {
        let mut time = scene
            .world()
            .get_resource::<Time>()
            .copied()
            .unwrap_or_default();
        let delta = unscaled_delta * time.scale;
        time.delta = delta as f32;
        time.elapsed += delta;
        scene.world_mut().insert_resource(time);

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
        // Scripts and physics see the bones as the animation has left them.
        Ik::restore(scene.world_mut());
        self.scripting.input.update(unscaled_delta);
        let messages = self.update_ui(scene, unscaled_delta);
        let axes = &self.settings.input.axes;
        self.scripting.begin_frame(scene, &frame, axes, &messages);
        self.run_fixed_steps(scene, fixed_steps as u32, fixed_delta as f32);
        let fraction = (self.fixed_rest / fixed_delta) as f32;
        Physics::show(scene.world_mut(), fraction);
        Physics2D::show(scene.world_mut(), fraction);

        self.scripting.update(scene);
        self.schedule.run(scene.world_mut());
        Ik::prepare(scene);
        let world = scene.world_mut();
        let output = Animators::update(world, delta as f32, unscaled_delta as f32);
        animation::finish(scene, &mut self.scripting, &output);
        animation::solve_ik(scene, delta as f32);
        self.scripting.send_animations(scene, &output);
        self.scripting.late_update(scene);
        Audio::update(scene);
        FrameOutcome {
            has_changed_scene: self.change_scene(scene),
            wants_to_quit: self.scripting.take_quit_request(),
        }
    }

    /// Lets the user interfaces of the game react to the input of this frame.
    fn update_ui(&mut self, scene: &mut Scene, delta: f64) -> Vec<UiMessage> {
        let world = scene.world_mut();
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
            is_gamepad: input.last_used_device() == "Gamepad",
            scroll_stick: input.right_stick().into(),
            text: std::mem::take(&mut self.text),
            time: input.time(),
            delta: delta as f32,
        };
        // Only canvases in the world depend on it.
        let (_, is_in_world) = events::find_canvases(scene.world_mut());
        let camera = is_in_world
            .then(|| game_camera(scene, self.screen_size))
            .flatten()
            .map(|(_, from)| from);
        events::update(scene, &ui_input, camera, self.screen_size)
    }

    fn run_fixed_steps(&mut self, scene: &mut Scene, count: u32, delta: f32) {
        let world = scene.world_mut();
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
            self.scripting.fixed_update(scene);
            let output = Animators::fixed_update(scene.world_mut(), delta);
            animation::finish(scene, &mut self.scripting, &output);
            self.scripting.send_animations(scene, &output);
            let step_start = Instant::now();
            let world = scene.world_mut();
            let mut messages = Physics::step(world, has_scripts);
            messages.append(&mut Physics2D::step(world, has_scripts));
            self.physics_stats.step_time = step_start.elapsed();
            self.scripting.send_collisions(scene, &messages);
            if start.elapsed() > MAX_FIXED_TIME {
                break;
            }
        }
        let world = scene.world();
        let bodies = world
            .get_resource::<Physics>()
            .map_or(0, Physics::active_bodies);
        let bodies_2d = world
            .get_resource::<Physics2D>()
            .map_or(0, Physics2D::active_bodies);
        self.physics_stats.active_bodies = bodies + bodies_2d;
    }
}
