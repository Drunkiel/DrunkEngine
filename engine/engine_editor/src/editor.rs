use std::{
    collections::{BTreeMap, BTreeSet},
    env, mem,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use egui::{
    Id, Key, KeyboardShortcut, Label, Modal, Modifiers, Panel, Rect, Ui, containers::menu::MenuBar,
    pos2, vec2,
};
use engine_build::BuildRequest;
use engine_core::EngineContext;
use engine_game::{GameRegistrar, GameSettings, engine_components};
use engine_project::{
    Project, ProjectError, assets,
    sections::{BuildScene, BuildSettings, PlayerSettings},
};
use engine_renderer::{RenderStats, ViewportFrame};
use engine_scene::{ComponentRegistry, bevy_ecs::schedule::Schedule, templates::ObjectTemplate};
use engine_scripting::ScriptStatus;

use crate::{
    DetachedHost, EditorCommand, EditorExtension, EditorRegistrar, GameBuild, HostId, PlayState,
    RegistryError, SceneEditor, SettingsRegistry, WindowDescriptor, WindowManager, WindowRegistry,
    context::Services,
    object_menu,
    preferences::{self, Preferences},
    project_dialog::{DialogResult, ProjectDialog, ProjectRequest},
    theme::{
        self,
        icons::{self, Icon},
    },
    window::DEFAULT_MENU,
};

/// Changes are written once nothing has changed for this long, so that typing
/// does not write the file for every letter.
const SAVE_DELAY: Duration = Duration::from_millis(500);

/// How often to look for changed scripts.
const SCRIPT_CHECK_INTERVAL: Duration = Duration::from_secs(1);

/// Another OS window advances the game if the responsible one has not been drawn for
/// this long, for example because it is minimized.
const HOST_TIMEOUT: Duration = Duration::from_millis(250);

/// The height of the menus and the controls of the game.
const BAR_HEIGHT: f32 = 26.0;

const FILE_MENU: &str = "File";
const EDIT_MENU: &str = "Edit";
const SCENES_FOLDER: &str = "Scenes";
const FIRST_SCENE: &str = "Main";

const SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
const UNDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
const REDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Y);
const REDO_ALTERNATIVE: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z);
// The next three work in the windows that show objects, see `object_shortcuts`.
const COPY: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::C);
const PASTE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::V);
const SELECT_ALL: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::A);
const DUPLICATE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::D);
const BUILD_AND_RUN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::B);
const PLAY: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::P);
const PAUSE: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::P);

/// The editor without an OS window or graphics API: menus, windows, commands,
/// the open project and the open scene.
pub struct Editor {
    registry: WindowRegistry,
    settings: SettingsRegistry,
    /// Collected from extensions and handed to the scene when the editor starts.
    components: ComponentRegistry,
    schedule: Schedule,
    windows: WindowManager,
    project: Option<Project>,
    scene: SceneEditor,
    viewports: Vec<ViewportFrame>,
    /// Hosts in which the user is dragging or typing.
    busy_hosts: BTreeSet<HostId>,
    /// The OS window that advances the running game, and when it last did.
    game_host: Option<(HostId, Instant)>,
    render_stats: BTreeMap<HostId, RenderStats>,
    build: GameBuild,
    dialog: Option<ProjectDialog>,
    /// Waits for the user to decide what happens to unsaved changes.
    unconfirmed: Option<SceneChange>,
    preferences: Preferences,
    /// `None` if preferences are not stored.
    preferences_path: Option<PathBuf>,
    save_at: Option<Instant>,
    exit_requested: bool,
    /// The user wants to play as soon as the prefab is closed.
    play_after_closing: bool,
}

/// What a menu asks for. Applied after the menu has been drawn.
enum MenuAction {
    Command(EditorCommand),
    NewScene,
    NewProject,
    OpenProject,
    OpenRecent(PathBuf),
    Save,
    Undo,
    Redo,
    Copy,
    Paste,
    Duplicate,
    Delete,
    SelectAll,
    Create(ObjectTemplate),
    Play,
    Pause,
    Step,
}

/// Something that closes the open scene.
enum SceneChange {
    New,
    Open(PathBuf),
    OpenPrefab(PathBuf),
    /// Back to the scene, and starts the game if `play` is true.
    ClosePrefab {
        play: bool,
    },
    Project(ProjectRequest),
    Exit,
}

impl Default for Editor {
    /// An editor that uses the preferences of the user.
    fn default() -> Self {
        Self::new(preferences::default_path())
    }
}

impl Editor {
    /// `preferences_path` is the file with the editor preferences. With `None`
    /// they are neither read nor written.
    pub fn new(preferences_path: Option<PathBuf>) -> Self {
        let preferences = preferences_path
            .as_deref()
            .map_or_else(Preferences::default, Preferences::load);
        Self {
            registry: WindowRegistry::default(),
            settings: SettingsRegistry::default(),
            components: engine_components(),
            schedule: Schedule::default(),
            windows: WindowManager::default(),
            project: None,
            scene: SceneEditor::new(Arc::default(), Schedule::default()),
            viewports: Vec::new(),
            busy_hosts: BTreeSet::new(),
            game_host: None,
            render_stats: BTreeMap::new(),
            build: GameBuild::default(),
            dialog: None,
            unconfirmed: None,
            preferences,
            preferences_path,
            save_at: None,
            exit_requested: false,
            play_after_closing: false,
        }
    }

    /// Has no effect on scenes after the editor has started.
    pub fn add_extension(&mut self, extension: &dyn EditorExtension) -> Result<(), RegistryError> {
        extension.register(&mut EditorRegistrar {
            windows: &mut self.registry,
            settings: &mut self.settings,
            game: GameRegistrar {
                components: &mut self.components,
                schedule: &mut self.schedule,
            },
        })?;
        log::info!("registered editor extension `{}`", extension.name());
        Ok(())
    }

    /// Opens the last project and the windows marked as open by default.
    /// Call after all extensions have been added.
    pub fn start(&mut self, engine: &EngineContext) {
        self.scene = SceneEditor::new(
            Arc::new(mem::take(&mut self.components)),
            mem::take(&mut self.schedule),
        );
        if let Some(path) = self.preferences.recent_projects.first().cloned()
            && let Err(error) = self.open_project(&path)
        {
            log::warn!("could not open the last project: {error}");
        }

        let mut defaults: Vec<_> = self
            .registry
            .descriptors()
            .filter(|d| d.open_by_default)
            .collect();
        // Center first, so that the other placements split it. The sort is stable.
        defaults.sort_by_key(|d| d.placement);
        let ids: Vec<_> = defaults.into_iter().map(|d| d.id.clone()).collect();
        for id in ids {
            self.open_window(&id, engine);
        }
        self.windows.show_first_tabs();
    }

    /// Runs one editor frame inside the root `ui` of an OS window.
    pub fn ui(&mut self, host: HostId, ui: &mut Ui, engine: &EngineContext) {
        let mut actions = Vec::new();
        // egui may run a frame more than once; only the last result counts.
        self.viewports.clear();
        self.read_shortcuts(ui, &mut actions);
        if host == HostId::MAIN {
            self.poll_scripts(ui, engine);
            self.poll_build(ui);
        }
        let settings = self.game_settings();
        self.scene.set_settings(settings);
        self.run_game(host, ui);

        if host == HostId::MAIN {
            Panel::top("editor_bar")
                .frame(theme::app_bar_frame())
                .show_separator_line(false)
                .resizable(false)
                .show(ui, |ui| self.top_bar(ui, &mut actions));
            Panel::bottom("editor_status")
                .frame(theme::app_bar_frame())
                .show_separator_line(false)
                .resizable(false)
                .show(ui, |ui| status_bar(ui, engine));
        }
        if self.scene.update_audio() {
            ui.ctx().request_repaint();
        }
        self.scene.show_animation();
        let (windows, mut services) = self.windows_and_services(engine);
        windows.show(host, ui, &mut services);
        self.scene.hide_animation();
        if host == HostId::MAIN {
            self.show_dialogs(ui);
        }

        let commands = self.windows.take_commands();
        actions.extend(commands.into_iter().map(MenuAction::Command));
        for action in actions {
            // Applying an action changes what is on screen.
            ui.ctx().request_repaint();
            self.apply(action, engine);
        }
        if mem::take(&mut self.play_after_closing) {
            self.apply(MenuAction::Play, engine);
        }
        let (windows, mut services) = self.windows_and_services(engine);
        windows.dispatch_events(&mut services);
        self.record_changes(host, ui);
        self.save_after_delay(ui);
    }

    /// Advances a running game. Every OS window draws on its own, but only one of them
    /// may do this. Otherwise the game would run several times as often as it is shown.
    fn run_game(&mut self, host: HostId, ui: &Ui) {
        if self.scene.play_state() != PlayState::Playing {
            self.game_host = None;
            return;
        }
        let now = Instant::now();
        let is_responsible = match self.game_host {
            Some((responsible, last)) => {
                responsible == host || now.duration_since(last) > HOST_TIMEOUT
            }
            None => true,
        };
        // egui may repeat a frame, for example when a window opens.
        if is_responsible && ui.ctx().current_pass_index() == 0 {
            self.game_host = Some((host, now));
            self.scene.update(now);
        }
        ui.ctx()
            .request_repaint_after(self.scene.time_to_update(Instant::now()));
    }

    /// Whether the frames of all OS windows should wait for the screen.
    pub fn uses_vertical_sync(&self) -> bool {
        self.scene.uses_vertical_sync()
    }

    /// Call after a frame was drawn, with the amount of work in its scenes.
    pub fn set_render_stats(&mut self, host: HostId, stats: RenderStats) {
        self.render_stats.insert(host, stats);
    }

    /// The pictures of scenes that the last frame needs.
    pub fn take_viewports(&mut self) -> Vec<ViewportFrame> {
        mem::take(&mut self.viewports)
    }

    /// The title of the main window without the name of the application.
    pub fn title(&self) -> String {
        let mut title = self.scene.name();
        if self.scene.is_prefab_open() {
            title += " (Prefab)";
        }
        if self.scene.is_dirty() {
            title.push('*');
        }
        if let Some(project) = &self.project {
            title += &format!(" - {}", project.name());
        }
        title
    }

    /// The OS windows that have to exist besides the main one.
    pub fn detached_hosts(&self) -> Vec<DetachedHost> {
        self.windows.detached_hosts()
    }

    /// The host whose OS window should come to the front, if any.
    pub fn take_focus_request(&mut self) -> Option<HostId> {
        self.windows.take_focus_request()
    }

    /// Closes a detached host after the user closed its OS window.
    pub fn close_host(&mut self, host: HostId, engine: &EngineContext) {
        let (windows, mut services) = self.windows_and_services(engine);
        windows.close_host(host, &mut services);
        self.busy_hosts.remove(&host);
        self.render_stats.remove(&host);
    }

    /// Exits, unless the user first has to decide about unsaved changes.
    pub fn request_exit(&mut self) {
        self.change_scene(SceneChange::Exit);
    }

    pub fn exit_requested(&self) -> bool {
        self.exit_requested
    }

    pub fn project(&self) -> Option<&Project> {
        self.project.as_ref()
    }

    /// Creates a project and opens it.
    pub fn create_project(&mut self, location: &Path, name: &str) -> Result<(), ProjectError> {
        let project = Project::create(location, name)?;
        self.set_project(project);
        Ok(())
    }

    pub fn open_project(&mut self, root: &Path) -> Result<(), ProjectError> {
        let project = Project::open(root)?;
        self.set_project(project);
        Ok(())
    }

    /// Writes unsaved changes of the project. Call before the editor exits.
    pub fn save_project(&mut self) {
        self.save_at = None;
        if let Some(project) = &mut self.project
            && let Err(error) = project.settings.save()
        {
            log::error!("could not save the project: {error}");
        }
    }

    fn set_project(&mut self, project: Project) {
        self.save_project();
        log::info!("opened project {}", project.root().display());
        self.build.clear();
        self.preferences.add_recent(project.root());
        let last_scene = self.preferences.last_scenes.get(project.root()).cloned();
        self.scene
            .open_project(project.root(), project.assets_folder());
        self.project = Some(project);
        self.open_first_scene(last_scene);
    }

    fn save_preferences(&self) {
        if let Some(path) = &self.preferences_path
            && let Err(error) = self.preferences.save(path)
        {
            log::warn!("could not save the editor preferences: {error}");
        }
    }

    // Scenes

    /// Opens the last scene of the project, or `Main`, which is created if the
    /// project does not have it.
    fn open_first_scene(&mut self, last_scene: Option<PathBuf>) {
        let Some(folder) = self.scenes_folder() else {
            return;
        };
        if let Some(path) = last_scene.filter(|path| path.is_file())
            && self.open_scene(&path)
        {
            return;
        }
        let main = folder.join(format!("{FIRST_SCENE}.{}", assets::SCENE_EXTENSION));
        if main.is_file() {
            if !self.open_scene(&main) {
                // Without a path, saving cannot overwrite the unreadable file.
                self.scene.reset_to_default(None);
                self.save_preferences();
            }
        } else {
            self.scene.reset_to_default(Some(main));
            self.save_scene();
        }
    }

    /// `None` without a project.
    fn scenes_folder(&self) -> Option<PathBuf> {
        let project = self.project.as_ref()?;
        Some(project.assets_folder().join(SCENES_FOLDER))
    }

    fn open_scene(&mut self, path: &Path) -> bool {
        match self.scene.open(path) {
            Ok(()) => {
                self.remember_scene();
                true
            }
            Err(error) => {
                log::error!("could not open the scene: {error}");
                false
            }
        }
    }

    /// Returns whether it was saved.
    fn save_scene(&mut self) -> bool {
        let path = match (self.scene.path(), self.scenes_folder()) {
            (Some(path), _) => path.to_owned(),
            (None, Some(folder)) => {
                assets::unused_path(&folder, "New Scene", Some(assets::SCENE_EXTENSION))
            }
            (None, None) => {
                log::warn!("create or open a project in the File menu to save the scene");
                return false;
            }
        };
        if let Err(error) = self.scene.save(&path) {
            log::error!("could not save the scene: {error}");
            return false;
        }
        self.remember_scene();
        true
    }

    fn remember_scene(&mut self) {
        if self.scene.is_prefab_open() {
            return;
        }
        if let (Some(project), Some(scene)) = (&self.project, self.scene.path()) {
            self.preferences
                .last_scenes
                .insert(project.root().to_owned(), scene.to_owned());
        }
        self.save_preferences();
    }

    /// Asks about unsaved changes first, if there are any.
    fn change_scene(&mut self, change: SceneChange) {
        // The changes made by a running game are never saved.
        self.scene.stop();
        self.scene.record_changes();
        // Opening a prefab does not close the scene.
        let is_kept = matches!(change, SceneChange::OpenPrefab(_)) && !self.scene.is_prefab_open();
        if self.scene.is_dirty() && !is_kept {
            self.unconfirmed = Some(change);
        } else {
            self.change_scene_now(change);
        }
    }

    fn change_scene_now(&mut self, change: SceneChange) {
        if self.scene.is_prefab_open() && !matches!(change, SceneChange::OpenPrefab(_)) {
            self.scene.close_prefab();
            if !matches!(change, SceneChange::ClosePrefab { .. }) {
                // The scene can have changes, too.
                self.change_scene(change);
                return;
            }
        }
        match change {
            SceneChange::OpenPrefab(path) => {
                if let Err(error) = self.scene.open_prefab(&path) {
                    log::error!("could not open the prefab: {error}");
                }
            }
            SceneChange::ClosePrefab { play } => self.play_after_closing |= play,
            SceneChange::New => {
                let path = self.scenes_folder().map(|folder| {
                    assets::unused_path(&folder, "New Scene", Some(assets::SCENE_EXTENSION))
                });
                let has_path = path.is_some();
                self.scene.reset_to_default(path);
                if has_path {
                    self.save_scene();
                }
            }
            SceneChange::Open(path) => {
                self.open_scene(&path);
            }
            SceneChange::Project(request) => {
                let result = match request {
                    ProjectRequest::Create { location, name } => {
                        self.create_project(&location, &name)
                    }
                    ProjectRequest::Open(root) => self.open_project(&root),
                };
                match (result, &mut self.dialog) {
                    (Ok(()), _) => self.dialog = None,
                    (Err(error), Some(dialog)) => dialog.set_error(error.to_string()),
                    (Err(error), None) => log::error!("could not open the project: {error}"),
                }
            }
            SceneChange::Exit => self.exit_requested = true,
        }
    }

    fn game_settings(&mut self) -> GameSettings {
        let project = self.project.as_mut();
        project.map_or_else(GameSettings::default, |project| {
            GameSettings::read(&mut project.settings)
        })
    }

    // Building

    /// Saves everything and builds the game as soon as the scripts are compiled.
    fn build_game(&mut self, run: bool) {
        if self.project.is_none() || self.build.is_running() {
            return;
        }
        self.scene.stop();
        self.scene.record_changes();
        if self.scene.is_dirty() && !self.save_scene() {
            return;
        }
        if let Err(error) = self.add_first_scene() {
            log::error!("could not change the build settings: {error}");
        }
        self.save_project();
        self.scene.import_changes();
        self.scene.scripting_mut().compile_changes();
        self.build.wait_for_scripts(run);
    }

    /// Uses the open scene if the user has not chosen any.
    fn add_first_scene(&mut self) -> Result<(), ProjectError> {
        let (Some(project), Some(scene)) = (&mut self.project, self.scene.path()) else {
            return Ok(());
        };
        let mut settings: BuildSettings = project.settings.get()?;
        if settings.scenes.is_empty()
            && !self.scene.is_prefab_open()
            && let Some(path) = project.scene_name(scene)
        {
            settings.scenes.push(BuildScene {
                path,
                enabled: true,
            });
            project.settings.set(&settings)?;
        }
        Ok(())
    }

    fn poll_build(&mut self, ui: &Ui) {
        self.build.poll();
        if self.build.is_waiting() {
            match self.scene.scripting().status() {
                ScriptStatus::Compiling => {}
                ScriptStatus::Failed => {
                    let error = "The scripts have errors, see the Console.";
                    self.build.fail(error.to_owned());
                }
                ScriptStatus::Empty | ScriptStatus::Ready => self.start_build(),
            }
        }
        if self.build.is_running() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
    }

    fn start_build(&mut self) {
        let Some(project) = &mut self.project else {
            return;
        };
        let settings = project.settings.get::<BuildSettings>();
        let player = project.settings.get::<PlayerSettings>();
        match (settings, player) {
            (Ok(settings), Ok(player)) => self.build.start(BuildRequest {
                project: project.root().to_owned(),
                name: player.product_name,
                settings,
                scripts: self.scene.scripting().project_files().cloned(),
            }),
            (Err(error), _) | (_, Err(error)) => self.build.fail(error.to_string()),
        }
    }

    /// Compiles changed scripts, and starts the game if the user is waiting for it.
    fn poll_scripts(&mut self, ui: &Ui, engine: &EngineContext) {
        if self.project.is_none() {
            return;
        }
        let was_stopped = self.scene.play_state() == PlayState::Stopped;
        self.scene.poll_scripts(Instant::now());
        self.scene.poll_assets(Instant::now());
        self.show_windows_on_play(was_stopped, engine);
        // Without input the editor does not draw, and would not notice changes.
        let interval = match self.scene.scripting().status() {
            ScriptStatus::Compiling => Duration::from_millis(50),
            _ => SCRIPT_CHECK_INTERVAL,
        };
        ui.ctx().request_repaint_after(interval);
    }

    /// Shows the windows that belong to a running game if it has just started.
    fn show_windows_on_play(&mut self, was_stopped: bool, engine: &EngineContext) {
        if !was_stopped || self.scene.play_state() != PlayState::Playing {
            return;
        }
        let ids: Vec<_> = self
            .registry
            .descriptors()
            .filter(|descriptor| descriptor.show_on_play)
            .map(|descriptor| descriptor.id.clone())
            .collect();
        for id in ids {
            self.open_window(&id, engine);
        }
    }

    /// Turns finished changes into undo steps.
    fn record_changes(&mut self, host: HostId, ui: &Ui) {
        let ctx = ui.ctx();
        if ctx.input(|i| i.pointer.any_down()) || ctx.text_edit_focused() {
            self.busy_hosts.insert(host);
        } else {
            self.busy_hosts.remove(&host);
        }
        if self.busy_hosts.is_empty() {
            self.scene.record_changes();
        }
    }

    fn windows_and_services<'a>(
        &'a mut self,
        engine: &'a EngineContext,
    ) -> (&'a mut WindowManager, Services<'a>) {
        let services = Services {
            engine,
            settings: &self.settings,
            project: self.project.as_mut(),
            scene: &mut self.scene,
            viewports: &mut self.viewports,
            render_stats: &self.render_stats,
            build: &self.build,
        };
        (&mut self.windows, services)
    }

    fn apply(&mut self, action: MenuAction, engine: &EngineContext) {
        match action {
            MenuAction::Command(command) => self.apply_command(command, engine),
            MenuAction::NewProject => {
                self.dialog = Some(ProjectDialog::create(&self.projects_folder()));
            }
            MenuAction::OpenProject => {
                self.dialog = Some(ProjectDialog::open(&self.projects_folder()));
            }
            MenuAction::OpenRecent(path) => {
                self.change_scene(SceneChange::Project(ProjectRequest::Open(path)));
            }
            MenuAction::NewScene => self.change_scene(SceneChange::New),
            MenuAction::Save => {
                self.save_project();
                self.save_scene();
            }
            MenuAction::Undo => self.scene.undo(),
            MenuAction::Redo => self.scene.redo(),
            MenuAction::Copy => {
                self.scene.copy_selection();
            }
            MenuAction::Paste => self.scene.paste(),
            MenuAction::SelectAll => {
                let all = self.scene.scene().descendants(None);
                self.scene.select_all(all);
            }
            MenuAction::Duplicate => self.scene.duplicate_selection(),
            MenuAction::Delete => self.scene.delete_selection(),
            MenuAction::Create(template) => {
                self.scene.create(template, None);
            }
            MenuAction::Play => match self.scene.play_state() {
                PlayState::Stopped if self.scene.is_prefab_open() => {
                    // The game consists of the scene.
                    self.change_scene(SceneChange::ClosePrefab { play: true });
                }
                PlayState::Stopped => {
                    let settings = self.game_settings();
                    self.scene.set_settings(settings);
                    self.scene.play();
                    self.show_windows_on_play(true, engine);
                }
                PlayState::Playing | PlayState::Paused => self.scene.stop(),
            },
            MenuAction::Pause => match self.scene.play_state() {
                PlayState::Playing => self.scene.pause(),
                PlayState::Paused => self.scene.play(),
                PlayState::Stopped => {}
            },
            MenuAction::Step if self.scene.is_prefab_open() => {}
            MenuAction::Step => {
                let settings = self.game_settings();
                self.scene.set_settings(settings);
                self.scene.step();
            }
        }
    }

    fn apply_command(&mut self, command: EditorCommand, engine: &EngineContext) {
        match command {
            EditorCommand::OpenWindow(id) => self.open_window(&id, engine),
            EditorCommand::CloseWindow(instance) => {
                let (windows, mut services) = self.windows_and_services(engine);
                windows.close(instance, &mut services);
            }
            EditorCommand::DockWindow(instance) => self.windows.dock_to_main(instance),
            EditorCommand::OpenScene(path) => self.change_scene(SceneChange::Open(path)),
            EditorCommand::SaveScene => {
                self.save_scene();
            }
            EditorCommand::OpenPrefab(path) => self.change_scene(SceneChange::OpenPrefab(path)),
            EditorCommand::ClosePrefab => {
                self.change_scene(SceneChange::ClosePrefab { play: false });
            }
            EditorCommand::BuildGame { run } => self.build_game(run),
            EditorCommand::CancelBuild => self.build.cancel(),
            EditorCommand::Exit => self.request_exit(),
        }
    }

    fn open_window(&mut self, id: &str, engine: &EngineContext) {
        let mut services = Services {
            engine,
            settings: &self.settings,
            project: self.project.as_mut(),
            scene: &mut self.scene,
            viewports: &mut self.viewports,
            render_stats: &self.render_stats,
            build: &self.build,
        };
        if let Err(error) = self.windows.open(id, &self.registry, &mut services) {
            log::error!("could not open window: {error}");
        }
    }

    /// Where project dialogs start: next to the last project.
    fn projects_folder(&self) -> PathBuf {
        self.preferences
            .recent_projects
            .first()
            .and_then(|path| path.parent())
            .map(Path::to_owned)
            .or_else(|| env::var_os("HOME").map(PathBuf::from))
            .unwrap_or_default()
    }

    fn show_dialogs(&mut self, ui: &Ui) {
        if let Some(dialog) = &mut self.dialog {
            match dialog.show(ui.ctx()) {
                DialogResult::Pending => {}
                DialogResult::Cancelled => self.dialog = None,
                DialogResult::Confirmed(request) => {
                    // The dialog closes once the project is open.
                    self.change_scene(SceneChange::Project(request));
                    ui.ctx().request_repaint();
                }
            }
        }
        self.show_unsaved_changes(ui);
    }

    fn show_unsaved_changes(&mut self, ui: &Ui) {
        let Some(change) = self.unconfirmed.take() else {
            return;
        };
        enum Answer {
            Save,
            Discard,
            Cancel,
        }
        // Without a project there is no place to save to.
        let can_save = self.scene.path().is_some() || self.project.is_some();
        let frame = theme::dialog_frame(&ui.ctx().global_style());
        let modal = Modal::new(Id::new("unsaved_changes"))
            .frame(frame)
            .show(ui.ctx(), |ui| {
                ui.set_width(360.0);
                ui.heading("Unsaved Changes");
                ui.add_space(10.0);
                ui.label(if can_save {
                    let kind = if self.scene.is_prefab_open() {
                        "prefab"
                    } else {
                        "scene"
                    };
                    let name = self.scene.name();
                    format!("The {kind} `{name}` has changes that are not saved.")
                } else {
                    "The scene will be lost, because it does not belong to a project.".to_owned()
                });
                ui.add_space(6.0);
                let mut answer = None;
                ui.horizontal(|ui| {
                    if can_save && ui.button("Save").clicked() {
                        answer = Some(Answer::Save);
                    }
                    if ui.button("Don't Save").clicked() {
                        answer = Some(Answer::Discard);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(Answer::Cancel);
                    }
                });
                answer
            });
        let escape = modal.should_close() && !modal.backdrop_response.clicked();
        match modal.inner.or(escape.then_some(Answer::Cancel)) {
            None => {
                self.unconfirmed = Some(change);
                return;
            }
            Some(Answer::Save) => {
                if self.save_scene() {
                    self.change_scene_now(change);
                }
            }
            Some(Answer::Discard) => self.change_scene_now(change),
            Some(Answer::Cancel) => {}
        }
        ui.ctx().request_repaint();
    }

    fn save_after_delay(&mut self, ui: &Ui) {
        let unsaved = self
            .project
            .as_ref()
            .is_some_and(|p| p.settings.has_unsaved_changes());
        if !unsaved {
            self.save_at = None;
            return;
        }
        let now = Instant::now();
        let has_input = ui.input(|i| !i.events.is_empty() || i.pointer.any_down());
        let save_at = match self.save_at {
            Some(time) if !has_input => time,
            _ => now + SAVE_DELAY,
        };
        if save_at <= now {
            self.save_project();
        } else {
            self.save_at = Some(save_at);
            ui.ctx().request_repaint_after(save_at - now);
        }
    }

    fn read_shortcuts(&self, ui: &Ui, actions: &mut Vec<MenuAction>) {
        // Dialogs must be answered first, and text fields have shortcuts of their own.
        if self.dialog.is_some() || self.unconfirmed.is_some() {
            return;
        }
        let is_typing = ui.ctx().text_edit_focused();
        ui.input_mut(|input| {
            let mut read = |shortcut: &KeyboardShortcut, action: MenuAction| {
                if input.consume_shortcut(shortcut) {
                    actions.push(action);
                }
            };
            // Shortcuts with more modifiers first, because the others match them too.
            read(&PAUSE, MenuAction::Pause);
            read(&PLAY, MenuAction::Play);
            read(&SAVE, MenuAction::Save);
            let build = EditorCommand::BuildGame { run: true };
            read(&BUILD_AND_RUN, MenuAction::Command(build));
            if !is_typing {
                read(&REDO_ALTERNATIVE, MenuAction::Redo);
                read(&REDO, MenuAction::Redo);
                read(&UNDO, MenuAction::Undo);
                read(&DUPLICATE, MenuAction::Duplicate);
            }
        });
    }

    /// The menus on the left, the controls of the game in the middle.
    fn top_bar(&self, ui: &mut Ui, actions: &mut Vec<MenuAction>) {
        let bar = ui.available_rect_before_wrap();
        let menus = MenuBar::new()
            .ui(ui, |ui| {
                ui.set_min_height(BAR_HEIGHT);
                self.menus(ui, actions);
                ui.cursor().left()
            })
            .inner;
        let bar = bar.with_max_y(bar.top() + BAR_HEIGHT);
        self.play_controls(ui, bar, menus, actions);
    }

    fn menus(&self, ui: &mut Ui, actions: &mut Vec<MenuAction>) {
        ui.menu_button(FILE_MENU, |ui| {
            theme::style_menu(ui);
            self.file_menu(ui, actions);
        });
        ui.menu_button(EDIT_MENU, |ui| {
            theme::style_menu(ui);
            self.edit_menu(ui, actions);
        });
        ui.menu_button("GameObject", |ui| {
            if let Some(template) = object_menu(ui) {
                actions.push(MenuAction::Create(template));
            }
        });
        // Menus appear in the order in which windows first use them, except
        // for the default one, which is last.
        let mut menus: Vec<&str> = Vec::new();
        for descriptor in self.registry.descriptors() {
            let menu = descriptor.menu.as_str();
            if ![DEFAULT_MENU, EDIT_MENU, FILE_MENU].contains(&menu) && !menus.contains(&menu) {
                menus.push(menu);
            }
        }
        menus.push(DEFAULT_MENU);
        for menu in menus {
            ui.menu_button(menu, |ui| {
                theme::style_menu(ui);
                self.window_menu(ui, menu, actions);
            });
        }
    }

    fn file_menu(&self, ui: &mut Ui, actions: &mut Vec<MenuAction>) {
        let mut item = |ui: &mut Ui, icon: Icon, title: &str, shortcut, enabled, action| {
            if theme::menu_action(ui, Some(icon), title, shortcut, enabled) {
                actions.push(action);
            }
        };
        let has_project = self.project.is_some();
        item(
            ui,
            icons::SCENE,
            "New Scene",
            None,
            has_project,
            MenuAction::NewScene,
        );
        item(
            ui,
            icons::SAVE,
            "Save",
            Some(&SAVE),
            has_project,
            MenuAction::Save,
        );
        ui.separator();
        item(
            ui,
            icons::PLUS,
            "New Project…",
            None,
            true,
            MenuAction::NewProject,
        );
        item(
            ui,
            icons::OPEN,
            "Open Project…",
            None,
            true,
            MenuAction::OpenProject,
        );
        ui.add_enabled_ui(!self.preferences.recent_projects.is_empty(), |ui| {
            theme::submenu(ui, icons::CLOCK, theme::TEXT, "Open Recent", |ui| {
                for path in &self.preferences.recent_projects {
                    let title = path.display().to_string();
                    item(
                        ui,
                        icons::FOLDER,
                        &title,
                        None,
                        true,
                        MenuAction::OpenRecent(path.clone()),
                    );
                }
            });
        });
        ui.separator();
        self.window_menu(ui, FILE_MENU, actions);
        let can_build = has_project && !self.build.is_running();
        let build = MenuAction::Command(EditorCommand::BuildGame { run: true });
        let title = "Build And Run";
        if theme::menu_action(
            ui,
            Some(icons::PLAY),
            title,
            Some(&BUILD_AND_RUN),
            can_build,
        ) {
            actions.push(build);
        }
        ui.separator();
        let mut item = |ui: &mut Ui, icon: Icon, title: &str, shortcut, enabled, action| {
            if theme::menu_action(ui, Some(icon), title, shortcut, enabled) {
                actions.push(action);
            }
        };
        let exit = MenuAction::Command(EditorCommand::Exit);
        item(ui, icons::EXIT, "Exit", None, true, exit);
    }

    fn edit_menu(&self, ui: &mut Ui, actions: &mut Vec<MenuAction>) {
        let mut item = |ui: &mut Ui, icon: Icon, title: &str, shortcut, enabled, action| {
            if theme::menu_action(ui, Some(icon), title, shortcut, enabled) {
                actions.push(action);
            }
        };
        let (undo, redo) = (self.scene.can_undo(), self.scene.can_redo());
        item(ui, icons::UNDO, "Undo", Some(&UNDO), undo, MenuAction::Undo);
        item(ui, icons::REDO, "Redo", Some(&REDO), redo, MenuAction::Redo);
        ui.separator();
        let selected = self.scene.selection().is_some();
        let paste = self.scene.can_paste();
        item(
            ui,
            icons::COPY,
            "Copy",
            Some(&COPY),
            selected,
            MenuAction::Copy,
        );
        item(
            ui,
            icons::PASTE,
            "Paste",
            Some(&PASTE),
            paste,
            MenuAction::Paste,
        );
        item(
            ui,
            icons::DUPLICATE,
            "Duplicate",
            Some(&DUPLICATE),
            selected,
            MenuAction::Duplicate,
        );
        item(
            ui,
            icons::TRASH,
            "Delete",
            None,
            selected,
            MenuAction::Delete,
        );
        item(
            ui,
            icons::SELECT_ALL,
            "Select All",
            Some(&SELECT_ALL),
            true,
            MenuAction::SelectAll,
        );
        ui.separator();
        self.window_menu(ui, EDIT_MENU, actions);
    }

    /// Play, Pause and Step in the middle of the bar, and the state of the game on its
    /// right.
    fn play_controls(&self, ui: &mut Ui, bar: Rect, menus_end: f32, actions: &mut Vec<MenuAction>) {
        let state = self.scene.play_state();
        let size = vec2(34.0, BAR_HEIGHT);
        let width = size.x * 3.0;
        // Not above the menus in narrow windows.
        let left = (bar.center().x - width / 2.0).max(menus_end + 16.0);
        let group = Rect::from_min_size(pos2(left, bar.top()), vec2(width, size.y));
        ui.painter()
            .rect_filled(group, theme::CORNER, theme::WINDOW);
        let buttons = [
            (
                icons::PLAY,
                state != PlayState::Stopped,
                "Play or stop (Ctrl+P)",
                MenuAction::Play,
            ),
            (
                icons::PAUSE,
                state == PlayState::Paused,
                "Pause (Ctrl+Shift+P)",
                MenuAction::Pause,
            ),
            (icons::STEP, false, "Run one step", MenuAction::Step),
        ];
        for (index, (icon, checked, tooltip, action)) in buttons.into_iter().enumerate() {
            let offset = vec2(index as f32 * size.x, 0.0);
            let rect = Rect::from_min_size(group.min + offset, size);
            let response = theme::play_button(ui, rect, icon, checked).on_hover_text(tooltip);
            if response.clicked() {
                actions.push(action);
            }
        }
        let progress = self.build.progress().map(|progress| {
            let percent = progress.fraction * 100.0;
            format!("Building the game: {}… {percent:.0}%", progress.text)
        });
        let note = match (state, self.scene.scripting().status()) {
            (PlayState::Stopped, ScriptStatus::Compiling) => Some("Compiling scripts…"),
            (PlayState::Stopped, ScriptStatus::Failed) => Some("The scripts have errors"),
            (PlayState::Stopped, _) => None,
            _ => Some("Changes made while playing are undone when you stop"),
        };
        if let Some(note) = progress.as_deref().or(note) {
            let rest = bar.with_min_x(group.right() + 16.0);
            ui.painter_at(rest).text(
                rest.right_center(),
                egui::Align2::RIGHT_CENTER,
                note,
                egui::FontId::proportional(12.0),
                theme::WARNING,
            );
        }
    }

    fn window_menu(&self, ui: &mut Ui, menu: &str, actions: &mut Vec<MenuAction>) {
        let descriptors = || self.registry.descriptors().filter(|d| d.menu == menu);
        let mut categories: Vec<&str> = Vec::new();
        for descriptor in descriptors() {
            match descriptor.category.as_deref() {
                None => self.window_entry(ui, descriptor, actions),
                Some(category) if !categories.contains(&category) => categories.push(category),
                Some(_) => {}
            }
        }
        for category in categories {
            theme::submenu(ui, icons::FOLDER, theme::TEXT_WEAK, category, |ui| {
                for descriptor in descriptors() {
                    if descriptor.category.as_deref() == Some(category) {
                        self.window_entry(ui, descriptor, actions);
                    }
                }
            });
        }
    }

    /// The entry of a single-instance window toggles it;
    /// the entry of a multi-instance window opens another one.
    fn window_entry(
        &self,
        ui: &mut Ui,
        descriptor: &WindowDescriptor,
        actions: &mut Vec<MenuAction>,
    ) {
        let open = if descriptor.allow_multiple {
            None
        } else {
            self.windows.instances_of(&descriptor.id).next()
        };
        let entry = theme::menu_toggle(ui, descriptor.icon, &descriptor.title, open.is_some());
        if entry.clicked() {
            actions.push(MenuAction::Command(match open {
                Some(instance) => EditorCommand::CloseWindow(instance),
                None => EditorCommand::OpenWindow(descriptor.id.clone()),
            }));
            ui.close();
        }
    }
}

/// Shows the latest log message, so that problems are visible without the Console.
fn status_bar(ui: &mut Ui, engine: &EngineContext) {
    ui.horizontal(|ui| match engine.log().last() {
        Some(entry) => {
            theme::log_level_icon(ui, entry.level);
            let line = entry.message.lines().next().unwrap_or_default();
            ui.add(Label::new(line).truncate());
        }
        // Keeps the height of the bar.
        None => {
            ui.label("");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EditorContext, EditorWindow, Placement, WindowDescriptor};

    struct Empty;

    impl EditorWindow for Empty {
        fn ui(&mut self, _ui: &mut Ui, _ctx: &mut EditorContext<'_>) {}
    }

    struct Extension;

    impl EditorExtension for Extension {
        fn name(&self) -> &str {
            "test"
        }

        fn register(&self, registrar: &mut EditorRegistrar<'_>) -> Result<(), RegistryError> {
            registrar.register_window(
                WindowDescriptor::new("default", "Default")
                    .placement(Placement::Bottom)
                    .open_by_default(),
                || Empty,
            )?;
            registrar.register_window(WindowDescriptor::new("closed", "Closed"), || Empty)
        }
    }

    #[test]
    fn extension_adds_windows_and_defaults_open() {
        let engine = EngineContext::default();
        let mut editor = Editor::new(None);
        editor.add_extension(&Extension).unwrap();
        editor.start(&engine);
        assert!(editor.windows.is_open("default"));
        assert!(!editor.windows.is_open("closed"));
    }

    #[test]
    fn scenes_are_saved_and_opened_with_the_project() {
        let folder = env::temp_dir().join(format!("engine_editor_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let preferences = folder.join("editor.json");
        let engine = EngineContext::default();

        let mut editor = Editor::new(Some(preferences.clone()));
        editor.start(&engine);
        assert_eq!(editor.title(), "Untitled");
        editor.create_project(&folder, "Game").unwrap();
        assert_eq!(editor.title(), "Main - Game");

        // With unsaved changes, leaving the scene needs a decision.
        editor.apply(MenuAction::Create(ObjectTemplate::Empty), &engine);
        editor.apply(MenuAction::NewScene, &engine);
        assert!(editor.unconfirmed.is_some());
        assert_eq!(editor.title(), "Main* - Game");
        editor.unconfirmed = None;
        editor.apply(MenuAction::Save, &engine);
        editor.apply(MenuAction::NewScene, &engine);
        assert_eq!(editor.title(), "New Scene - Game");

        let mut editor = Editor::new(Some(preferences));
        editor.start(&engine);
        assert_eq!(editor.title(), "New Scene - Game");
        let main = editor.scenes_folder().unwrap().join("Main.scene");
        editor.apply_command(EditorCommand::OpenScene(main), &engine);
        assert_eq!(editor.title(), "Main - Game");
        // Camera, light, sky and the empty object.
        assert_eq!(editor.scene.scene().siblings(None).len(), 4);
        editor.request_exit();
        assert!(editor.exit_requested());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn duplicate_ids_are_rejected() {
        let mut editor = Editor::new(None);
        editor.add_extension(&Extension).unwrap();
        assert_eq!(
            editor.add_extension(&Extension),
            Err(RegistryError::DuplicateId("default".to_owned()))
        );
    }

    #[test]
    fn commands_are_applied() {
        let engine = EngineContext::default();
        let mut editor = Editor::new(None);
        editor.add_extension(&Extension).unwrap();
        editor.apply_command(EditorCommand::OpenWindow("closed".to_owned()), &engine);
        assert!(editor.windows.is_open("closed"));
        editor.apply_command(EditorCommand::OpenWindow("missing".to_owned()), &engine);
        editor.apply_command(EditorCommand::Exit, &engine);
        assert!(editor.exit_requested());
    }

    #[test]
    fn a_full_frame_runs_without_a_gpu() {
        let engine = EngineContext::default();
        let mut editor = Editor::new(None);
        editor.add_extension(&Extension).unwrap();
        editor.start(&engine);
        let egui = egui::Context::default();
        for _ in 0..3 {
            let mut output = egui.run_ui(egui::RawInput::default(), |ui| {
                editor.ui(HostId::MAIN, ui, &engine);
            });
            // There is no renderer here to consume the textures.
            output.textures_delta.clear();
        }
        assert!(editor.windows.is_open("default"));
    }
}
