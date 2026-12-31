use std::{collections::BTreeMap, path::PathBuf};

use egui::{Color32, Rect, Shape, Ui, pos2};
use engine_core::EngineContext;
use engine_project::Project;
use engine_renderer::{RenderStats, ViewportFrame};
use engine_scene::render::RenderView;

use crate::{GameBuild, HostId, SceneEditor, WindowInstanceId, settings::SettingsRegistry};

/// Something that happened in the editor. Sent to every open window.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EditorEvent {
    WindowOpened {
        instance: WindowInstanceId,
        window_id: String,
    },
    WindowClosed {
        instance: WindowInstanceId,
        window_id: String,
    },
}

/// A request from a window or menu, applied once the frame has been drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EditorCommand {
    OpenWindow(String),
    CloseWindow(WindowInstanceId),
    /// Moves a window from an OS window of its own back to the main one.
    DockWindow(WindowInstanceId),
    /// Asks what to do with unsaved changes first.
    OpenScene(PathBuf),
    SaveScene,
    /// Opens a prefab for editing. The scene waits with its changes until it is closed.
    OpenPrefab(PathBuf),
    /// Goes back to the scene. Asks what to do with unsaved changes first.
    ClosePrefab,
    /// Saves everything, then turns the project into a game that runs without the editor, and
    /// starts it if `run` is true.
    BuildGame {
        run: bool,
    },
    CancelBuild,
    /// Asks what to do with unsaved changes first.
    Exit,
}

/// Everything windows can access, before it is known which window asks.
pub(crate) struct Services<'a> {
    pub engine: &'a EngineContext,
    pub settings: &'a SettingsRegistry,
    pub project: Option<&'a mut Project>,
    pub scene: &'a mut SceneEditor,
    pub viewports: &'a mut Vec<ViewportFrame>,
    pub render_stats: &'a BTreeMap<HostId, RenderStats>,
    pub build: &'a GameBuild,
}

impl Services<'_> {
    /// `focused` tells whether the window receives keyboard shortcuts.
    pub fn context<'b>(
        &'b mut self,
        instance: WindowInstanceId,
        focused: bool,
        commands: &'b mut Vec<EditorCommand>,
    ) -> EditorContext<'b> {
        EditorContext {
            instance,
            focused,
            engine: self.engine,
            settings: self.settings,
            project: self.project.as_deref_mut(),
            scene: self.scene,
            viewports: self.viewports,
            render_stats: self.render_stats,
            build: self.build,
            commands,
        }
    }
}

/// What an [`EditorWindow`](crate::EditorWindow) may access.
pub struct EditorContext<'a> {
    instance: WindowInstanceId,
    focused: bool,
    engine: &'a EngineContext,
    settings: &'a SettingsRegistry,
    project: Option<&'a mut Project>,
    scene: &'a mut SceneEditor,
    viewports: &'a mut Vec<ViewportFrame>,
    render_stats: &'a BTreeMap<HostId, RenderStats>,
    build: &'a GameBuild,
    commands: &'a mut Vec<EditorCommand>,
}

impl EditorContext<'_> {
    pub fn engine(&self) -> &EngineContext {
        self.engine
    }

    /// The open project, if there is one.
    pub fn project(&mut self) -> Option<&mut Project> {
        self.project.as_deref_mut()
    }

    /// The open scene and the selection. There always is a scene.
    pub fn scene(&self) -> &SceneEditor {
        self.scene
    }

    pub fn scene_mut(&mut self) -> &mut SceneEditor {
        self.scene
    }

    /// The game that is being built with [`EditorCommand::BuildGame`].
    pub fn build(&self) -> &GameBuild {
        self.build
    }

    /// What all pictures of scenes in all OS windows contained when they were last drawn.
    pub fn render_stats(&self) -> RenderStats {
        let mut sum = RenderStats::default();
        for stats in self.render_stats.values() {
            sum.objects += stats.objects;
            sum.triangles += stats.triangles;
        }
        sum
    }

    /// Shows a picture of a scene in `rect`. A window can show one per frame.
    pub fn show_scene(&mut self, ui: &Ui, rect: Rect, view: RenderView) {
        let shape = self.scene_shape(ui, rect, view);
        ui.painter().add(shape);
    }

    /// Like [`show_scene`](Self::show_scene), for windows that place the picture
    /// behind something they have drawn already.
    pub fn scene_shape(&mut self, ui: &Ui, rect: Rect, view: RenderView) -> Shape {
        let size = (rect.size() * ui.ctx().pixels_per_point()).round();
        self.scaled_scene_shape(rect, [size.x as u32, size.y as u32], view)
    }

    /// Like [`scene_shape`](Self::scene_shape), for a picture with another number of pixels
    /// than the part of the window in which it is shown.
    pub fn scaled_scene_shape(&mut self, rect: Rect, size: [u32; 2], view: RenderView) -> Shape {
        let id = self.instance.0;
        // egui may run a frame more than once; only the last result counts.
        self.viewports.retain(|viewport| viewport.id != id);
        self.viewports.push(ViewportFrame { id, size, view });
        let whole_texture = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        Shape::image(
            ViewportFrame::texture(id),
            rect,
            whole_texture,
            Color32::WHITE,
        )
    }

    /// The registered pages of project settings.
    pub fn settings_pages(&self) -> &SettingsRegistry {
        self.settings
    }

    /// Draws a page of project settings. Does nothing without an open project.
    pub fn show_settings_page(&mut self, id: &str, ui: &mut Ui) {
        if let Some(project) = self.project.as_deref_mut() {
            self.settings.show(id, ui, project, self.scene);
        }
    }

    /// The window this context was created for.
    pub fn instance(&self) -> WindowInstanceId {
        self.instance
    }

    /// Whether keyboard shortcuts such as Delete are meant for this window.
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Queues a request for the editor.
    pub fn send(&mut self, command: EditorCommand) {
        self.commands.push(command);
    }

    /// Opens a registered window by its descriptor id.
    pub fn open_window(&mut self, window_id: impl Into<String>) {
        self.send(EditorCommand::OpenWindow(window_id.into()));
    }

    pub fn close_self(&mut self) {
        self.send(EditorCommand::CloseWindow(self.instance));
    }
}
