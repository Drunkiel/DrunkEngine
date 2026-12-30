use egui::Ui;

use crate::{
    EditorContext, EditorEvent,
    theme::icons::{self, Icon},
};

/// Identifies one open window. Never reused while the editor is running.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowInstanceId(pub(crate) u64);

/// Identifies an OS window of the editor. Never reused while the editor is running.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct HostId(pub(crate) u64);

impl HostId {
    /// The window with the menu bar. The editor exits when it is closed.
    pub const MAIN: Self = Self(0);
}

/// Where a window is docked when it opens. The user can move it afterwards.
///
/// The editor starts with the first ones, and each splits what is there already. So `Right`
/// takes the whole height, and `Bottom` the width of `Left` and `Center`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Placement {
    #[default]
    Center,
    Left,
    Bottom,
    Right,
    /// In an OS window of its own.
    Floating,
}

pub(crate) const DEFAULT_MENU: &str = "Window";

/// Describes a kind of window to the editor.
#[derive(Clone, Debug)]
pub struct WindowDescriptor {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) icon: Icon,
    pub(crate) menu: String,
    pub(crate) category: Option<String>,
    pub(crate) placement: Placement,
    pub(crate) allow_multiple: bool,
    pub(crate) open_by_default: bool,
    pub(crate) has_margin: bool,
    pub(crate) show_on_play: bool,
}

impl WindowDescriptor {
    /// `id` must be unique and stable; use a prefix, e.g. `"my_plugin.graph"`.
    /// `title` is shown in the menu and on the tab.
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            icon: icons::WINDOW,
            menu: DEFAULT_MENU.to_owned(),
            category: None,
            placement: Placement::default(),
            allow_multiple: false,
            open_by_default: false,
            has_margin: true,
            show_on_play: false,
        }
    }

    /// Shown on the tab and in the menu.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = icon;
        self
    }

    /// Lists the window in another top-level menu instead of "Window".
    pub fn menu(mut self, menu: impl Into<String>) -> Self {
        self.menu = menu.into();
        self
    }

    /// Groups the window in a submenu of its menu.
    pub fn category(mut self, category: impl Into<String>) -> Self {
        self.category = Some(category.into());
        self
    }

    pub fn placement(mut self, placement: Placement) -> Self {
        self.placement = placement;
        self
    }

    /// Lets the user open several independent instances.
    /// Otherwise opening the window again focuses the existing one.
    pub fn allow_multiple(mut self) -> Self {
        self.allow_multiple = true;
        self
    }

    /// Lets the contents reach the edges of the window, e.g. for pictures.
    pub fn without_margin(mut self) -> Self {
        self.has_margin = false;
        self
    }

    /// Brings the window to the front when the user starts the game.
    pub fn show_on_play(mut self) -> Self {
        self.show_on_play = true;
        self
    }

    /// Opens the window when the editor starts.
    pub fn open_by_default(mut self) -> Self {
        self.open_by_default = true;
        self
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }
}

/// A tool shown in a dockable editor window.
///
/// Lifecycle: created by its factory, `on_open`, then any number of `ui` and
/// `on_event` calls, then `on_close`, then dropped. `toolbar` and `ui`
/// are only called while the window's tab is visible.
pub trait EditorWindow {
    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>);

    /// Adds controls to the toolbar above the content. Windows that add none
    /// have no toolbar.
    fn toolbar(&mut self, _ui: &mut Ui, _ctx: &mut EditorContext<'_>) {}

    fn on_open(&mut self, _ctx: &mut EditorContext<'_>) {}

    fn on_event(&mut self, _event: &EditorEvent, _ctx: &mut EditorContext<'_>) {}

    fn on_close(&mut self, _ctx: &mut EditorContext<'_>) {}
}
