use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fmt, mem,
};

use egui::{Id, Pos2, Response, Ui, Vec2, WidgetText, vec2};
use egui_dock::{DockArea, DockState, NodeIndex, NodePath, TabViewer};

use crate::{
    EditorCommand, EditorEvent, EditorWindow, HostId, Placement, WindowInstanceId, WindowRegistry,
    context::Services,
    theme::{
        self,
        icons::{self, Icon},
    },
};

const DEFAULT_DETACHED_SIZE: Vec2 = vec2(900.0, 560.0);

struct OpenWindow {
    window: Box<dyn EditorWindow>,
    window_id: String,
    title: String,
    icon: Icon,
    placement: Placement,
    has_margin: bool,
    /// Distinguishes instances of the same window in tab titles, from 1.
    ordinal: usize,
}

impl OpenWindow {
    fn full_title(&self) -> String {
        if self.ordinal > 1 {
            format!("{} ({})", self.title, self.ordinal)
        } else {
            self.title.clone()
        }
    }
}

/// The contents of one OS window.
struct Host {
    dock: DockState<WindowInstanceId>,
    size: Vec2,
    origin: Option<(HostId, Pos2)>,
}

/// Describes an OS window that has to exist besides the main one.
#[derive(Clone, Debug, PartialEq)]
pub struct DetachedHost {
    pub id: HostId,
    pub title: String,
    /// Initial size of the contents, in points.
    pub size: Vec2,
    /// Where the window was dropped: a position in points inside another host.
    pub origin: Option<(HostId, Pos2)>,
}

/// Creates, shows, docks and closes window instances.
///
/// Every OS window is a *host* with its own docking layout. The main host
/// always exists. The others appear when a tab is moved out of its host, and
/// disappear together with their last tab.
pub struct WindowManager {
    windows: BTreeMap<WindowInstanceId, OpenWindow>,
    hosts: BTreeMap<HostId, Host>,
    next_id: u64,
    next_host: u64,
    focus_request: Option<HostId>,
    events: Vec<EditorEvent>,
    commands: Vec<EditorCommand>,
}

impl Default for WindowManager {
    fn default() -> Self {
        let main = Host {
            dock: new_dock(Vec::new()),
            size: Vec2::ZERO,
            origin: None,
        };
        Self {
            windows: BTreeMap::new(),
            hosts: BTreeMap::from([(HostId::MAIN, main)]),
            next_id: 0,
            next_host: HostId::MAIN.0 + 1,
            focus_request: None,
            events: Vec::new(),
            commands: Vec::new(),
        }
    }
}

fn new_dock(tabs: Vec<WindowInstanceId>) -> DockState<WindowInstanceId> {
    let mut dock = DockState::new(tabs);
    "Move to New Window".clone_into(&mut dock.translations.tab_context_menu.eject_button);
    dock
}

impl WindowManager {
    /// Opens a window. If it is already open and does not allow multiple
    /// instances, focuses it and returns the existing instance.
    pub(crate) fn open(
        &mut self,
        window_id: &str,
        registry: &WindowRegistry,
        services: &mut Services<'_>,
    ) -> Result<WindowInstanceId, WindowError> {
        let descriptor = registry
            .descriptor(window_id)
            .ok_or_else(|| WindowError::UnknownWindow(window_id.to_owned()))?;
        let existing = self.instances_of(window_id).next();
        if !descriptor.allow_multiple
            && let Some(existing) = existing
        {
            self.focus(existing);
            return Ok(existing);
        }

        let (descriptor, window) = registry
            .create(window_id)
            .ok_or_else(|| WindowError::UnknownWindow(window_id.to_owned()))?;
        let ordinal = 1 + self
            .windows
            .values()
            .filter(|w| w.window_id == window_id)
            .map(|w| w.ordinal)
            .max()
            .unwrap_or(0);
        let instance = WindowInstanceId(self.next_id);
        self.next_id += 1;

        if descriptor.placement == Placement::Floating {
            self.add_host(vec![instance], DEFAULT_DETACHED_SIZE, None);
        } else {
            self.dock_window(instance, descriptor.placement);
        }
        let mut open = OpenWindow {
            window,
            window_id: window_id.to_owned(),
            title: descriptor.title.clone(),
            icon: descriptor.icon,
            placement: descriptor.placement,
            has_margin: descriptor.has_margin,
            ordinal,
        };
        open.window
            .on_open(&mut services.context(instance, false, &mut self.commands));
        self.windows.insert(instance, open);
        self.events.push(EditorEvent::WindowOpened {
            instance,
            window_id: window_id.to_owned(),
        });
        Ok(instance)
    }

    /// Closes a window. Returns `false` if it is not open.
    pub(crate) fn close(
        &mut self,
        instance: WindowInstanceId,
        services: &mut Services<'_>,
    ) -> bool {
        self.remove_tab(instance);
        self.finish_closing(instance, services)
    }

    pub fn is_open(&self, window_id: &str) -> bool {
        self.instances_of(window_id).next().is_some()
    }

    pub fn instances_of(&self, window_id: &str) -> impl Iterator<Item = WindowInstanceId> {
        self.windows
            .iter()
            .filter(move |(_, w)| w.window_id == window_id)
            .map(|(id, _)| *id)
    }

    /// All hosts except the main one.
    pub fn detached_hosts(&self) -> Vec<DetachedHost> {
        self.hosts
            .iter()
            .filter(|(id, _)| **id != HostId::MAIN)
            .map(|(id, host)| {
                let titles: Vec<_> = host
                    .dock
                    .iter_all_tabs()
                    .filter_map(|(_, tab)| self.windows.get(tab))
                    .map(OpenWindow::full_title)
                    .collect();
                DetachedHost {
                    id: *id,
                    title: titles.join(", "),
                    size: host.size,
                    origin: host.origin,
                }
            })
            .collect()
    }

    /// Shows the first window of every placement, so that it is not hidden behind
    /// those that were opened after it.
    pub(crate) fn show_first_tabs(&mut self) {
        let mut shown = Vec::new();
        for (instance, open) in &self.windows {
            if !shown
                .iter()
                .any(|(placement, _)| *placement == open.placement)
            {
                shown.push((open.placement, *instance));
            }
        }
        // In reverse, so that the first window of all has the focus in the end.
        for (_, instance) in shown.into_iter().rev() {
            self.focus(instance);
        }
        self.focus_request = None;
    }

    /// The host whose OS window should come to the front, if any.
    pub fn take_focus_request(&mut self) -> Option<HostId> {
        self.focus_request.take()
    }

    /// Closes a detached host and all windows in it.
    pub(crate) fn close_host(&mut self, id: HostId, services: &mut Services<'_>) {
        if id == HostId::MAIN {
            return;
        }
        if let Some(host) = self.hosts.remove(&id) {
            for (_, instance) in host.dock.iter_all_tabs() {
                self.finish_closing(*instance, services);
            }
        }
    }

    /// Moves a window back to the main host.
    pub(crate) fn dock_to_main(&mut self, instance: WindowInstanceId) {
        let Some(open) = self.windows.get(&instance) else {
            return;
        };
        let placement = open.placement;
        if self.host_of(instance) != Some(HostId::MAIN) {
            self.remove_tab(instance);
            self.dock_window(instance, placement);
        }
        self.focus(instance);
    }

    /// Draws the windows of a host and lets the user rearrange or close them.
    pub(crate) fn show(&mut self, id: HostId, ui: &mut Ui, services: &mut Services<'_>) {
        let Some(host) = self.hosts.get_mut(&id) else {
            return;
        };
        if host.dock.iter_all_tabs().next().is_none() {
            let text = "No windows are docked here. Use the Window menu to open one.";
            theme::empty_state(ui, icons::WINDOW, text);
            return;
        }

        let sizes = leaf_sizes(&host.dock);
        let tab_count = host.dock.iter_all_tabs().count();
        let style = theme::dock_style(ui.style());
        let focused = host.dock.find_active_focused().map(|(_, id)| *id);
        let mut dropped_outside = Vec::new();
        let mut viewer = Viewer {
            windows: &mut self.windows,
            commands: &mut self.commands,
            services,
            focused,
            in_main_host: id == HostId::MAIN,
            can_detach: id == HostId::MAIN || tab_count > 1,
            dropped_outside: &mut dropped_outside,
        };
        DockArea::new(&mut host.dock)
            .style(style)
            // Tabs are closed from their context menu or with the middle button.
            .show_close_buttons(false)
            .show_leaf_close_all_buttons(false)
            .show_leaf_collapse_buttons(false)
            .show_inside(ui, &mut viewer);

        let pointer = ui.input(|i| i.pointer.interact_pos());
        self.move_floating_tabs(id, &sizes, &dropped_outside, pointer);
        self.close_missing(services);
    }

    /// Sends pending events to all open windows.
    pub(crate) fn dispatch_events(&mut self, services: &mut Services<'_>) {
        for event in mem::take(&mut self.events) {
            for (instance, open) in &mut self.windows {
                open.window.on_event(
                    &event,
                    &mut services.context(*instance, false, &mut self.commands),
                );
            }
        }
    }

    /// Takes the requests queued by windows since the last call.
    pub fn take_commands(&mut self) -> Vec<EditorCommand> {
        mem::take(&mut self.commands)
    }

    fn add_host(
        &mut self,
        tabs: Vec<WindowInstanceId>,
        size: Vec2,
        origin: Option<(HostId, Pos2)>,
    ) {
        let id = HostId(self.next_host);
        self.next_host += 1;
        self.hosts.insert(
            id,
            Host {
                dock: new_dock(tabs),
                size,
                origin,
            },
        );
    }

    fn host_of(&self, instance: WindowInstanceId) -> Option<HostId> {
        self.hosts
            .iter()
            .find(|(_, host)| host.dock.find_tab(&instance).is_some())
            .map(|(id, _)| *id)
    }

    /// Takes a tab out of its host, and removes the host if that was the last one.
    fn remove_tab(&mut self, instance: WindowInstanceId) {
        let Some(id) = self.host_of(instance) else {
            return;
        };
        if let Some(host) = self.hosts.get_mut(&id) {
            if let Some(path) = host.dock.find_tab(&instance) {
                host.dock.remove_tab(path);
            }
            if id != HostId::MAIN && host.dock.iter_all_tabs().next().is_none() {
                self.hosts.remove(&id);
            }
        }
    }

    /// Gives an OS window to every tab that was dropped outside of `source` or
    /// that the docking library turned into a panel floating inside it.
    fn move_floating_tabs(
        &mut self,
        source: HostId,
        sizes: &BTreeMap<WindowInstanceId, Vec2>,
        dropped_outside: &[WindowInstanceId],
        pointer: Option<Pos2>,
    ) {
        let Some(host) = self.hosts.get_mut(&source) else {
            return;
        };
        let mut docked = Vec::new();
        let mut floating = Vec::new();
        for (path, tab) in host.dock.iter_all_tabs() {
            if !path.surface.is_main() || dropped_outside.contains(tab) {
                floating.push(*tab);
            } else {
                docked.push(*tab);
            }
        }
        // The only tab of a detached host already has an OS window for itself.
        if source != HostId::MAIN && docked.is_empty() && floating.len() == 1 {
            if host.dock.main_surface().num_tabs() == 0 {
                host.dock = new_dock(floating);
            }
            return;
        }
        for tab in floating {
            self.remove_tab(tab);
            let size = sizes.get(&tab).copied().unwrap_or(DEFAULT_DETACHED_SIZE);
            self.add_host(vec![tab], size, pointer.map(|pos| (source, pos)));
        }
    }

    /// Closes windows whose tab is gone. Tabs can disappear in several ways, so
    /// compare with the layouts instead of tracking each of them.
    fn close_missing(&mut self, services: &mut Services<'_>) {
        let shown: BTreeSet<_> = self
            .hosts
            .values()
            .flat_map(|host| host.dock.iter_all_tabs().map(|(_, id)| *id))
            .collect();
        let missing: Vec<_> = self
            .windows
            .keys()
            .filter(|id| !shown.contains(id))
            .copied()
            .collect();
        for instance in missing {
            self.finish_closing(instance, services);
        }
    }

    fn finish_closing(&mut self, instance: WindowInstanceId, services: &mut Services<'_>) -> bool {
        let Some(mut open) = self.windows.remove(&instance) else {
            return false;
        };
        open.window
            .on_close(&mut services.context(instance, false, &mut self.commands));
        self.events.push(EditorEvent::WindowClosed {
            instance,
            window_id: open.window_id,
        });
        true
    }

    fn focus(&mut self, instance: WindowInstanceId) {
        let Some(id) = self.host_of(instance) else {
            return;
        };
        self.focus_request = Some(id);
        let Some(host) = self.hosts.get_mut(&id) else {
            return;
        };
        if let Some(path) = host.dock.find_tab(&instance)
            && host.dock.set_active_tab(path).is_err()
        {
            log::warn!("could not activate the tab of {instance:?}");
        }
        if let Some(node) = node_containing(&host.dock, |id| *id == instance) {
            host.dock.set_focused_node_and_surface(node);
        }
    }

    /// Adds a tab to the main host next to windows with the same placement, or
    /// creates a new dock area for that placement.
    fn dock_window(&mut self, instance: WindowInstanceId, placement: Placement) {
        let Some(host) = self.hosts.get_mut(&HostId::MAIN) else {
            return;
        };
        let dock = &mut host.dock;
        if dock.iter_all_tabs().next().is_none() {
            *dock = new_dock(vec![instance]);
            return;
        }

        let windows = &self.windows;
        let neighbour = node_containing(dock, |id| {
            windows.get(id).is_some_and(|w| w.placement == placement)
        });
        if let Some(node) = neighbour {
            dock.set_focused_node_and_surface(node);
            dock.push_to_focused_leaf(instance);
            return;
        }

        // The fraction is the share of the left or top part.
        let main = dock.main_surface_mut();
        let root = NodeIndex::root();
        match placement {
            Placement::Center | Placement::Floating => main.push_to_first_leaf(instance),
            Placement::Left => {
                main.split_left(root, 0.2, vec![instance]);
            }
            Placement::Right => {
                main.split_right(root, 0.77, vec![instance]);
            }
            Placement::Bottom => {
                main.split_below(root, 0.7, vec![instance]);
            }
        }
    }
}

fn node_containing(
    dock: &DockState<WindowInstanceId>,
    matches: impl Fn(&WindowInstanceId) -> bool,
) -> Option<NodePath> {
    dock.iter_all_nodes()
        .find(|(_, node)| node.tabs().is_some_and(|tabs| tabs.iter().any(&matches)))
        .map(|(path, _)| path)
}

/// Size of the area each tab is shown in, so that it can keep it when detached.
fn leaf_sizes(dock: &DockState<WindowInstanceId>) -> BTreeMap<WindowInstanceId, Vec2> {
    let mut sizes = BTreeMap::new();
    for (_, node) in dock.iter_all_nodes() {
        // Nodes that have not been drawn yet have no usable size.
        if let (Some(tabs), Some(rect)) = (node.tabs(), node.rect())
            && rect.is_finite()
            && rect.is_positive()
        {
            sizes.extend(tabs.iter().map(|tab| (*tab, rect.size())));
        }
    }
    sizes
}

struct Viewer<'a, 's> {
    windows: &'a mut BTreeMap<WindowInstanceId, OpenWindow>,
    commands: &'a mut Vec<EditorCommand>,
    services: &'a mut Services<'s>,
    focused: Option<WindowInstanceId>,
    in_main_host: bool,
    /// The only tab of a detached host already has an OS window for itself.
    can_detach: bool,
    dropped_outside: &'a mut Vec<WindowInstanceId>,
}

impl TabViewer for Viewer<'_, '_> {
    type Tab = WindowInstanceId;

    fn id(&mut self, tab: &mut Self::Tab) -> Id {
        Id::new(("editor_window", tab.0))
    }

    fn title(&mut self, tab: &mut Self::Tab) -> WidgetText {
        match self.windows.get(tab) {
            Some(open) => theme::tab_title(&open.full_title()).into(),
            None => "Closed".into(),
        }
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut Self::Tab) {
        if let Some(open) = self.windows.get_mut(tab) {
            let focused = self.focused == Some(*tab) && ui.input(|i| i.focused);
            let mut ctx = self.services.context(*tab, focused, self.commands);
            theme::toolbar(ui, |ui| open.window.toolbar(ui, &mut ctx));
            theme::content_frame(open.has_margin).show(ui, |ui| open.window.ui(ui, &mut ctx));
        }
    }

    fn on_tab_button(&mut self, tab: &mut Self::Tab, response: &Response) {
        if let Some(open) = self.windows.get(tab) {
            theme::paint_tab(response, open.icon, self.focused == Some(*tab));
        }
        if response.middle_clicked() {
            self.commands.push(EditorCommand::CloseWindow(*tab));
        }
        if response.drag_stopped() {
            let screen = response.ctx.content_rect();
            // Unlike the latest position, this one is still known if the pointer
            // left the OS window in the same frame.
            let pointer = response.ctx.input(|i| i.pointer.interact_pos());
            if pointer.is_none_or(|pos| !screen.contains(pos)) {
                self.dropped_outside.push(*tab);
            }
        }
    }

    fn context_menu(&mut self, ui: &mut Ui, tab: &mut Self::Tab, _path: NodePath) {
        // The docking library adds its own items below, in the same style.
        theme::style_menu(ui);
        if theme::menu_item(ui, "Close Tab", false).clicked() {
            self.commands.push(EditorCommand::CloseWindow(*tab));
            ui.close();
        }
        if !self.in_main_host && theme::menu_item(ui, "Dock to Main Window", false).clicked() {
            self.commands.push(EditorCommand::DockWindow(*tab));
            ui.close();
        }
    }

    fn allowed_in_windows(&self, _tab: &mut Self::Tab) -> bool {
        self.can_detach
    }

    /// Windows add their own scroll areas where they need them.
    fn scroll_bars(&self, _tab: &Self::Tab) -> [bool; 2] {
        [false, false]
    }
}

#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum WindowError {
    UnknownWindow(String),
}

impl fmt::Display for WindowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownWindow(id) => write!(f, "no window with id `{id}` is registered"),
        }
    }
}

impl Error for WindowError {}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc, sync::Arc};

    use engine_core::EngineContext;
    use engine_scene::bevy_ecs::schedule::Schedule;

    use super::*;
    use crate::{EditorContext, SceneEditor, SettingsRegistry, WindowDescriptor};

    type Calls = Rc<RefCell<Vec<String>>>;

    struct TestWindow {
        calls: Calls,
    }

    impl EditorWindow for TestWindow {
        fn ui(&mut self, _ui: &mut Ui, _ctx: &mut EditorContext<'_>) {}

        fn on_open(&mut self, ctx: &mut EditorContext<'_>) {
            self.calls
                .borrow_mut()
                .push(format!("open {}", ctx.instance().0));
        }

        fn on_event(&mut self, event: &EditorEvent, ctx: &mut EditorContext<'_>) {
            let kind = match event {
                EditorEvent::WindowOpened { .. } => "opened",
                EditorEvent::WindowClosed { .. } => "closed",
            };
            self.calls
                .borrow_mut()
                .push(format!("{kind} seen by {}", ctx.instance().0));
        }

        fn on_close(&mut self, ctx: &mut EditorContext<'_>) {
            self.calls
                .borrow_mut()
                .push(format!("close {}", ctx.instance().0));
        }
    }

    /// Services without a project.
    struct Setup {
        registry: WindowRegistry,
        settings: SettingsRegistry,
        engine: EngineContext,
        scene: SceneEditor,
        manager: WindowManager,
        calls: Calls,
    }

    impl Setup {
        fn with<R>(
            &mut self,
            f: impl FnOnce(&mut WindowManager, &WindowRegistry, &mut Services<'_>) -> R,
        ) -> R {
            let mut services = Services {
                engine: &self.engine,
                settings: &self.settings,
                project: None,
                scene: &mut self.scene,
                viewports: &mut Vec::new(),
                render_stats: &std::collections::BTreeMap::new(),
                build: &Default::default(),
            };
            f(&mut self.manager, &self.registry, &mut services)
        }

        fn open(&mut self, id: &str) -> WindowInstanceId {
            self.with(|manager, registry, services| manager.open(id, registry, services))
                .unwrap()
        }

        fn close(&mut self, instance: WindowInstanceId) -> bool {
            self.with(|manager, _, services| manager.close(instance, services))
        }

        fn docked(&self, host: HostId) -> Vec<WindowInstanceId> {
            let host = &self.manager.hosts[&host];
            host.dock.iter_all_tabs().map(|(_, id)| *id).collect()
        }

        fn drop_outside(&mut self, source: HostId, instance: WindowInstanceId) {
            let sizes = BTreeMap::from([(instance, vec2(300.0, 200.0))]);
            let pointer = Some(egui::pos2(-50.0, 10.0));
            self.manager
                .move_floating_tabs(source, &sizes, &[instance], pointer);
        }
    }

    fn setup() -> Setup {
        let calls = Calls::default();
        let mut registry = WindowRegistry::default();
        for descriptor in [
            WindowDescriptor::new("single", "Single"),
            WindowDescriptor::new("multi", "Multi").allow_multiple(),
            WindowDescriptor::new("left", "Left").placement(Placement::Left),
            WindowDescriptor::new("right", "Right").placement(Placement::Right),
            WindowDescriptor::new("bottom", "Bottom").placement(Placement::Bottom),
            WindowDescriptor::new("floating", "Floating").placement(Placement::Floating),
        ] {
            let calls = calls.clone();
            registry
                .register(descriptor, move || TestWindow {
                    calls: calls.clone(),
                })
                .unwrap();
        }
        Setup {
            registry,
            settings: SettingsRegistry::default(),
            engine: EngineContext::default(),
            scene: SceneEditor::new(Arc::default(), Schedule::default()),
            manager: WindowManager::default(),
            calls,
        }
    }

    #[test]
    fn single_window_is_reused() {
        let mut setup = setup();
        let first = setup.open("single");
        setup.open("left");
        assert_eq!(setup.open("single"), first);
        assert_eq!(setup.docked(HostId::MAIN).len(), 2);
    }

    #[test]
    fn multiple_windows_get_separate_instances() {
        let mut setup = setup();
        let first = setup.open("multi");
        let second = setup.open("multi");
        assert_ne!(first, second);
        assert_eq!(setup.manager.windows[&second].full_title(), "Multi (2)");
        assert_eq!(setup.docked(HostId::MAIN).len(), 2);
    }

    #[test]
    fn unknown_window_is_an_error() {
        let mut setup = setup();
        let result =
            setup.with(|manager, registry, services| manager.open("missing", registry, services));
        assert_eq!(
            result,
            Err(WindowError::UnknownWindow("missing".to_owned()))
        );
        assert!(setup.docked(HostId::MAIN).is_empty());
    }

    #[test]
    fn every_placement_docks_the_window() {
        let mut setup = setup();
        for id in ["single", "left", "right", "bottom", "multi"] {
            setup.open(id);
        }
        assert_eq!(setup.docked(HostId::MAIN).len(), 5);
        assert!(setup.manager.detached_hosts().is_empty());
    }

    #[test]
    fn lifecycle_and_events_run_in_order() {
        let mut setup = setup();
        let first = setup.open("single");
        setup.open("left");
        setup.with(|manager, _, services| manager.dispatch_events(services));
        setup.calls.borrow_mut().clear();

        assert!(setup.close(first));
        assert!(!setup.close(first));
        setup.with(|manager, _, services| manager.dispatch_events(services));

        assert_eq!(*setup.calls.borrow(), ["close 0", "closed seen by 1"]);
        assert!(!setup.manager.is_open("single"));
        assert_eq!(setup.docked(HostId::MAIN).len(), 1);
    }

    #[test]
    fn can_reopen_after_closing_everything() {
        let mut setup = setup();
        let first = setup.open("left");
        setup.close(first);
        assert_ne!(setup.open("left"), first);
        assert_eq!(setup.docked(HostId::MAIN).len(), 1);
    }

    #[test]
    fn dropping_a_tab_outside_creates_a_host() {
        let mut setup = setup();
        let left = setup.open("left");
        setup.open("single");
        setup.drop_outside(HostId::MAIN, left);

        let hosts = setup.manager.detached_hosts();
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].title, "Left");
        assert_eq!(hosts[0].size, vec2(300.0, 200.0));
        assert_eq!(
            hosts[0].origin,
            Some((HostId::MAIN, egui::pos2(-50.0, 10.0)))
        );
        assert_eq!(setup.docked(hosts[0].id), [left]);
        assert_eq!(setup.docked(HostId::MAIN).len(), 1);
        // The window itself was moved, not closed and opened again.
        assert_eq!(*setup.calls.borrow(), ["open 0", "open 1"]);

        // The only tab of a detached host stays where it is.
        setup.drop_outside(hosts[0].id, left);
        assert_eq!(setup.manager.detached_hosts(), hosts);
    }

    #[test]
    fn docking_back_removes_the_empty_host() {
        let mut setup = setup();
        let left = setup.open("left");
        setup.drop_outside(HostId::MAIN, left);
        assert!(setup.docked(HostId::MAIN).is_empty());

        setup.manager.dock_to_main(left);
        assert!(setup.manager.detached_hosts().is_empty());
        assert_eq!(setup.docked(HostId::MAIN), [left]);
        assert_eq!(setup.manager.take_focus_request(), Some(HostId::MAIN));
    }

    #[test]
    fn closing_a_host_closes_its_windows() {
        let mut setup = setup();
        let floating = setup.open("floating");
        let host = setup.manager.detached_hosts()[0].id;
        assert_eq!(setup.docked(host), [floating]);

        setup.with(|manager, _, services| manager.close_host(host, services));
        assert!(!setup.manager.is_open("floating"));
        assert!(setup.manager.detached_hosts().is_empty());
        assert_eq!(*setup.calls.borrow(), ["open 0", "close 0"]);

        // The main host cannot be closed.
        setup.open("single");
        setup.with(|manager, _, services| manager.close_host(HostId::MAIN, services));
        assert!(setup.manager.is_open("single"));
    }
}
