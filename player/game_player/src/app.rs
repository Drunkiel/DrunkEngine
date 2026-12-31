use std::{
    error::Error,
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

use egui::{
    CentralPanel, Color32, Event, FontData, FontDefinitions, FontFamily, FullOutput, Pos2, Rect,
    Ui, ViewportId, pos2,
};
use engine_game::{
    FrameClock, Game, GamePlugin, GameRegistrar, GameSettings, InputReader, engine_components,
    splash::{self, Splash},
};
use engine_project::sections::{SplashSettings, WindowMode};
use engine_renderer::{RenderOutcome, Renderer, UiFrame, ViewportFrame};
use engine_scene::{
    Scene, SceneFile,
    assets::Assets,
    bevy_ecs::schedule::Schedule,
    components::Time,
    engine_assets::{AssetLibrary, DEFAULT_FONT_BOLD, TextureAsset},
    glam::Vec2,
    render,
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    monitor::MonitorHandle,
    window::{Fullscreen, Window, WindowId},
};

use crate::files::{self, GameFiles};

/// Longer frames of the splash screen count as this much, so that loading does not skip a part
/// of it.
const LONGEST_SPLASH_FRAME: f32 = 0.05;

/// How often to look whether the window can be seen again.
const HIDDEN_INTERVAL: Duration = Duration::from_millis(100);

const GAME_VIEW: u64 = 0;

pub fn run(mut files: GameFiles, plugins: &[&dyn GamePlugin]) -> Result<(), Box<dyn Error>> {
    let settings = GameSettings::read(&mut files.project.settings);
    if let Some(path) = files::log_file(&settings.player)
        && let Err(error) = engine_core::logging::write_to(&path)
    {
        log::warn!("could not write to {}: {error}", path.display());
    }
    let splash = files.project.settings.get().unwrap_or_default();

    let mut components = engine_components();
    let mut schedule = Schedule::default();
    for plugin in plugins {
        plugin.register(&mut GameRegistrar {
            components: &mut components,
            schedule: &mut schedule,
        })?;
    }
    let mut scene = Scene::new(Arc::new(components));
    scene.world_mut().insert_resource(Time::default());
    let mut game = Game::new(schedule, false);
    game.set_settings(&mut scene, settings);

    let event_loop = EventLoop::new()?;
    let mut app = App {
        assets: load_assets(&files),
        files,
        splash_settings: splash,
        scene,
        game,
        window: None,
        stage: Stage::Loading,
        clock: FrameClock::default(),
        splash_time: 0.0,
        last_frame: Instant::now(),
        is_focused: true,
        failure: None,
    };
    event_loop.run_app(&mut app)?;
    match app.failure.take() {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Reads the assets in a thread, so that the splash screen can be drawn.
fn load_assets(files: &GameFiles) -> Receiver<AssetLibrary> {
    let folder = files.project.assets_folder();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        // Fails only if the window was closed in the meantime.
        let _ = sender.send(AssetLibrary::open(folder));
    });
    receiver
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// The assets are being read.
    Loading,
    /// The first scene is open, but its images may still be on their way to the graphics card.
    /// Counts the pictures of it.
    Preparing(u32),
    Running,
}

struct App {
    files: GameFiles,
    assets: Receiver<AssetLibrary>,
    splash_settings: SplashSettings,
    scene: Scene,
    game: Game,
    /// Created when the event loop starts, dropped before it ends.
    window: Option<GameWindow>,
    stage: Stage,
    clock: FrameClock,
    /// Seconds since the splash screen has appeared.
    splash_time: f32,
    last_frame: Instant,
    is_focused: bool,
    /// An error that ended the event loop.
    failure: Option<Box<dyn Error>>,
}

struct GameWindow {
    egui: egui::Context,
    events: egui_winit::State,
    input: InputReader,
    splash: Splash,
    renderer: Renderer,
    window: Arc<Window>,
    is_hidden: bool,
}

impl GameWindow {
    fn new(
        event_loop: &ActiveEventLoop,
        game: &Game,
        logo: Option<&TextureAsset>,
    ) -> Result<Self, Box<dyn Error>> {
        let player = &game.settings().player;
        let monitor = event_loop.primary_monitor();
        let monitor = monitor.or_else(|| event_loop.available_monitors().next());
        let wanted = PhysicalSize::new(player.window_width.max(1), player.window_height.max(1));
        let fullscreen = match player.window_mode {
            WindowMode::Windowed => None,
            WindowMode::Borderless => Some(Fullscreen::Borderless(None)),
            WindowMode::ExclusiveFullscreen => Some(exclusive(monitor, wanted)),
        };
        let attributes = Window::default_attributes()
            .with_title(&player.product_name)
            .with_inner_size(wanted)
            .with_resizable(player.resizable)
            .with_fullscreen(fullscreen);
        let window = Arc::new(event_loop.create_window(attributes)?);
        let size = window.inner_size();
        let renderer = Renderer::new(window.clone(), [size.width, size.height])?;
        let egui = egui::Context::default();
        egui.set_fonts(fonts());
        // Ctrl and + belong to the game.
        egui.options_mut(|options| options.zoom_with_keyboard = false);
        let events = egui_winit::State::new(
            egui.clone(),
            ViewportId::ROOT,
            &*window,
            Some(window.scale_factor() as f32),
            None,
            usize::try_from(renderer.max_texture_side()).ok(),
        );
        Ok(Self {
            splash: Splash::new(&egui, logo),
            egui,
            events,
            input: InputReader::default(),
            renderer,
            window,
            is_hidden: false,
        })
    }
}

/// Only for the name of the game on the splash screen.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let data = Arc::new(FontData::from_static(DEFAULT_FONT_BOLD));
    fonts.font_data.insert("name".to_owned(), data);
    let family = fonts.families.entry(FontFamily::Proportional).or_default();
    family.insert(0, "name".to_owned());
    fonts
}

/// The resolution of the screen that is most like the wanted size. A window without borders if
/// the window system has none, as Wayland.
fn exclusive(monitor: Option<MonitorHandle>, wanted: PhysicalSize<u32>) -> Fullscreen {
    let modes = monitor
        .into_iter()
        .flat_map(|monitor| monitor.video_modes());
    let best = modes.min_by_key(|mode| {
        let size = mode.size();
        let difference = size.width.abs_diff(wanted.width) + size.height.abs_diff(wanted.height);
        (difference, u32::MAX - mode.refresh_rate_millihertz())
    });
    best.map_or(Fullscreen::Borderless(None), Fullscreen::Exclusive)
}

impl App {
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: Box<dyn Error>) {
        self.failure = Some(error);
        event_loop.exit();
    }

    /// Whether the game goes on. It waits while the player uses another window.
    fn is_active(&self) -> bool {
        self.is_focused || self.game.settings().player.run_in_background
    }

    /// The end of the part of the splash screen in which nothing changes.
    fn splash_end(&self) -> f32 {
        let settings = &self.splash_settings;
        if settings.enabled {
            settings.fade.max(0.0) + settings.duration.max(0.0)
        } else {
            0.0
        }
    }

    /// Opens the first scene once the assets are there.
    fn load(&mut self) -> Result<(), Box<dyn Error>> {
        // This takes a moment, which nobody notices while the logos do not move.
        let is_fading =
            self.splash_settings.enabled && self.splash_time < self.splash_settings.fade;
        if self.stage != Stage::Loading || is_fading {
            return Ok(());
        }
        let library = match self.assets.try_recv() {
            Ok(library) => library,
            Err(TryRecvError::Empty) => return Ok(()),
            Err(TryRecvError::Disconnected) => return Err("the assets cannot be read".into()),
        };
        self.scene.world_mut().insert_resource(Assets::new(library));
        if let Some(folder) = &self.files.scripts
            && !self
                .game
                .scripting
                .open_compiled(folder, self.files.dotnet.as_deref())
        {
            return Err("the scripts of the game cannot be used".into());
        }
        let path = self.game.scene_path(&self.scene, 0);
        let path = path.ok_or("the game has no scenes")?;
        self.scene.load(&SceneFile::read(&path)?);
        self.stage = Stage::Preparing(0);
        Ok(())
    }

    /// Advances the splash screen, and starts the game at its end.
    fn advance(&mut self, delta: f32, wants_to_skip: bool) {
        let end = self.splash_end();
        self.splash_time += delta.min(LONGEST_SPLASH_FRAME);
        let is_ready = match (&self.stage, &self.window) {
            // The first pictures only find out which images are needed.
            (Stage::Preparing(count), Some(window)) => *count > 2 && !window.renderer.is_loading(),
            (stage, _) => *stage == Stage::Running,
        };
        if !is_ready {
            self.splash_time = self.splash_time.min(end);
        } else if wants_to_skip && self.splash_settings.can_skip {
            self.splash_time = self.splash_time.max(end);
        }
        if is_ready && self.stage != Stage::Running && self.splash_time >= end {
            let path = self.game.scene_path(&self.scene, 0);
            self.game.start(&mut self.scene, path.as_deref());
            self.clock.restart();
            self.stage = Stage::Running;
        }
    }

    /// Runs a frame of the game if one is due. Returns whether the game wants to end.
    fn run_frame(&mut self) -> bool {
        let (limit, longest) = {
            let settings = self.game.settings();
            (
                settings.graphics.frame_rate_limit,
                settings.time.maximum_timestep,
            )
        };
        let Some(delta) = self.clock.tick(Instant::now(), limit) else {
            return false;
        };
        let delta = delta.as_secs_f64().min(longest);
        self.game.run_frame(&mut self.scene, delta).wants_to_quit
    }

    fn draw(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Box<dyn Error>> {
        self.load()?;
        let now = Instant::now();
        let delta = now.duration_since(self.last_frame).as_secs_f32();
        self.last_frame = now;
        let Some(mut window) = self.window.take() else {
            return Ok(());
        };
        let raw_input = window.events.take_egui_input(&window.window);
        let context = window.egui.clone();
        let is_skipping = raw_input.events.iter().any(|event| {
            matches!(
                event,
                Event::Key { pressed: true, .. } | Event::PointerButton { pressed: true, .. }
            )
        });
        let vertical_sync = self.game.settings().graphics.vertical_sync;
        window.renderer.set_vertical_sync(vertical_sync);
        self.window = Some(window);
        self.advance(delta, is_skipping);
        let Some(mut window) = self.window.take() else {
            return Ok(());
        };

        let mut wants_to_quit = false;
        let mut viewports = Vec::new();
        let FullOutput {
            platform_output,
            textures_delta,
            shapes,
            pixels_per_point,
            ..
        } = context.run_ui(raw_input, |ui| {
            CentralPanel::no_frame().show(ui, |ui| {
                // egui may repeat a frame.
                if ui.ctx().current_pass_index() == 0 {
                    wants_to_quit = self.update(ui, &mut window.input);
                }
                viewports = self.paint(ui, &window.splash);
            });
        });
        window
            .events
            .handle_platform_output(&window.window, platform_output);
        let frame = UiFrame {
            textures_delta,
            primitives: context.tessellate(shapes, pixels_per_point),
            pixels_per_point,
            viewports,
        };
        let outcome = window.renderer.render(frame, || {
            if vertical_sync {
                window.window.pre_present_notify();
            }
        })?;
        window.is_hidden = outcome == RenderOutcome::Hidden;
        self.window = Some(window);
        if let Stage::Preparing(count) = &mut self.stage {
            *count += 1;
        }
        if wants_to_quit {
            event_loop.exit();
        }
        Ok(())
    }

    /// Passes the input to the game and advances it. Returns whether it wants to end.
    fn update(&mut self, ui: &Ui, reader: &mut InputReader) -> bool {
        let rect = ui.max_rect();
        let size = (rect.size() * ui.ctx().pixels_per_point()).round();
        self.game.set_screen_size(Vec2::new(size.x, size.y));
        let is_active = self.is_active();
        let mut wants_to_quit = false;
        if self.stage == Stage::Running && is_active {
            let is_over = ui.input(|input| input.pointer.has_pointer());
            let input = reader.read(ui, rect, self.game.screen_size(), is_over);
            self.game.add_input(input);
            wants_to_quit = self.run_frame();
            if let Some(text) = Game::take_copied_text(&mut self.scene) {
                ui.ctx().copy_text(text);
            }
        }
        let is_paused = self.stage == Stage::Running && !is_active;
        self.game.update_audio(&mut self.scene, is_paused);
        wants_to_quit
    }

    fn paint(&self, ui: &Ui, splash: &Splash) -> Vec<ViewportFrame> {
        let rect = ui.max_rect();
        let mut viewports = Vec::new();
        let screen = self.game.screen_size();
        if self.stage != Stage::Loading
            && rect.is_positive()
            && let Some(view) = render::game_view(&self.scene, screen)
        {
            viewports.push(ViewportFrame {
                id: GAME_VIEW,
                size: [screen.x as u32, screen.y as u32],
                view,
            });
            let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            let texture = ViewportFrame::texture(GAME_VIEW);
            ui.painter().image(texture, rect, whole, Color32::WHITE);
        }
        let settings = &self.splash_settings;
        if settings.enabled {
            if let Some(visible) = splash::visibility(settings, self.splash_time) {
                let name = &self.game.settings().player.product_name;
                splash.paint(ui.painter(), rect, settings, name, visible);
            }
        } else if self.stage != Stage::Running {
            ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
        }
        viewports
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        match GameWindow::new(event_loop, &self.game, self.files.logo().as_ref()) {
            Ok(window) => {
                window.window.request_redraw();
                self.window = Some(window);
                self.last_frame = Instant::now();
            }
            Err(error) => self.fail(event_loop, error),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match &event {
            WindowEvent::RedrawRequested => {
                if let Err(error) = self.draw(event_loop) {
                    self.fail(event_loop, error);
                }
                return;
            }
            WindowEvent::CloseRequested => {
                event_loop.exit();
                return;
            }
            WindowEvent::Focused(is_focused) => {
                self.is_focused = *is_focused;
                if self.is_active() {
                    self.clock.restart();
                }
                // Keys that are released now are not reported any more.
                self.game.scripting.input.release_all();
            }
            _ => {}
        }
        let Some(window) = &mut self.window else {
            return;
        };
        if let WindowEvent::Resized(size) = &event {
            window.renderer.resize([size.width, size.height]);
        }
        let _ = window.events.on_window_event(&window.window, &event);
        window.window.request_redraw();
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(window) = &self.window else {
            return;
        };
        let now = Instant::now();
        let wait = if window.is_hidden {
            HIDDEN_INTERVAL
        } else if self.stage != Stage::Running {
            Duration::ZERO
        } else if self.is_active() {
            self.clock.time_to_next(now)
        } else {
            // Until something happens, but sounds that were paused need no picture.
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        };
        if wait.is_zero() {
            window.window.request_redraw();
            event_loop.set_control_flow(ControlFlow::Wait);
        } else {
            let last = self.last_frame + wait;
            if window.is_hidden && now >= last {
                window.window.request_redraw();
            }
            event_loop.set_control_flow(ControlFlow::WaitUntil(now + wait));
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        if self.stage == Stage::Running {
            // Scripts may save something.
            self.game.stop(&mut self.scene);
        }
        // The window needs the connection to the display, which closes with the event loop.
        self.window = None;
    }
}
