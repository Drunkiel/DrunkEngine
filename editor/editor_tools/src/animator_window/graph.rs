//! The states as boxes, with arrows for the transitions.

use egui::{
    Align2, Color32, CursorIcon, FontId, Key, Modifiers, PointerButton, Pos2, Rect, Response,
    Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use engine_editor::{
    engine_assets::{
        AssetLibrary,
        animation::{
            BlendTree, Layer, MachineId, Motion, StateId, TOP, Transition, TransitionSource,
            TransitionTarget,
        },
    },
    theme::{self, icons, kind},
};

use super::{AnimatorWindow, Live, Selection};
use crate::asset_fields::{DraggedClip, DraggedGroup, released};

/// Of the boxes, at normal size.
const NODE: Vec2 = vec2(168.0, 36.0);
const GRID: f32 = 20.0;

const ENTRY: Color32 = Color32::from_rgb(0x3c, 0x8f, 0x4f);
const ANY: Color32 = Color32::from_rgb(0x3a, 0x8a, 0x92);
const EXIT: Color32 = Color32::from_rgb(0x9c, 0x44, 0x44);
const MACHINE: Color32 = Color32::from_rgb(0x4a, 0x55, 0x78);
const DEFAULT: Color32 = Color32::from_rgb(0xb8, 0x72, 0x28);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Node {
    Entry,
    Any,
    Exit,
    /// Everything outside of the state machine that is open.
    Up,
    State(StateId),
    Machine(MachineId),
}

impl Node {
    /// The box in the state machine `open` that contains a state.
    fn of_state(layer: &Layer, open: MachineId, id: StateId) -> Option<Self> {
        let machine = layer.state(id)?.machine;
        if machine == open {
            return Some(Self::State(id));
        }
        Some(Self::around(layer, open, machine))
    }

    /// The box in `open` that contains the state machine, or is it.
    fn around(layer: &Layer, open: MachineId, machine: MachineId) -> Self {
        let mut above = layer.machines_above(machine);
        let inside = above.find(|machine| machine.parent == open && machine.id != open);
        inside.map_or(Self::Up, |machine| Self::Machine(machine.id))
    }

    /// Where the arrow of a transition begins and ends in the state machine `open`. `None` if
    /// it is not seen there.
    fn ends(layer: &Layer, open: MachineId, transition: &Transition) -> Option<(Self, Self)> {
        let (from, home) = match transition.from {
            TransitionSource::Entry => (Self::Entry, TOP),
            TransitionSource::MachineEntry(id) => (Self::Entry, id),
            TransitionSource::Any => (Self::Any, open),
            TransitionSource::State(id) => {
                (Self::of_state(layer, open, id)?, layer.state(id)?.machine)
            }
            TransitionSource::Machine(id) => {
                (Self::around(layer, open, id), layer.machine(id)?.parent)
            }
        };
        if from == Self::Entry && home != open {
            return None;
        }
        let to = match transition.to {
            TransitionTarget::Exit if home == open => Self::Exit,
            TransitionTarget::Exit => return None,
            TransitionTarget::State(id) => Self::of_state(layer, open, id)?,
            TransitionTarget::Machine(id) => Self::around(layer, open, id),
        };
        // What happens inside of another box is not seen, and what concerns only those
        // outside neither.
        let is_own = from != to || matches!(from, Self::State(_));
        let is_elsewhere = to == Self::Up && matches!(from, Self::Any | Self::Entry);
        (is_own && !is_elsewhere).then_some((from, to))
    }

    fn source(self, open: MachineId) -> Option<TransitionSource> {
        match self {
            Self::Entry => Some(TransitionSource::entry_of(open)),
            Self::Any => Some(TransitionSource::Any),
            Self::State(id) => Some(TransitionSource::State(id)),
            Self::Machine(id) => Some(TransitionSource::Machine(id)),
            Self::Exit | Self::Up => None,
        }
    }

    fn position(self, layer: &mut Layer, open: MachineId) -> Option<&mut [f32; 2]> {
        match self {
            Self::State(id) => return layer.state_mut(id).map(|state| &mut state.position),
            Self::Machine(id) => {
                return layer.machine_mut(id).map(|machine| &mut machine.position);
            }
            _ => {}
        }
        if open == TOP {
            return match self {
                Self::Entry => Some(&mut layer.entry_position),
                Self::Any => Some(&mut layer.any_position),
                Self::Exit => Some(&mut layer.exit_position),
                _ => None,
            };
        }
        let machine = layer.machine_mut(open)?;
        match self {
            Self::Entry => Some(&mut machine.entry_position),
            Self::Any => Some(&mut machine.any_position),
            Self::Exit => Some(&mut machine.exit_position),
            _ => Some(&mut machine.up_position),
        }
    }
}

/// The places that a transition to a box with more in it can lead to.
struct Choice {
    from: TransitionSource,
    targets: Vec<(String, TransitionTarget)>,
    at: Pos2,
}

/// Which part of the graph is visible, and what the user does there.
pub struct View {
    /// The point of the graph in the middle of the window.
    center: Vec2,
    zoom: f32,
    needs_fit: bool,
    /// The node that is moved, and how far the pointer is from its corner.
    dragged: Option<(Node, Vec2)>,
    /// A transition from here is being made.
    connecting: Option<TransitionSource>,
    /// Where it leads to is not clear yet.
    choice: Option<Choice>,
    /// What was clicked to open the menu, and where in the graph.
    menu: (Option<Hit>, Vec2),
}

impl Default for View {
    fn default() -> Self {
        Self {
            center: Vec2::ZERO,
            zoom: 1.0,
            needs_fit: true,
            dragged: None,
            connecting: None,
            choice: None,
            menu: (None, Vec2::ZERO),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Node(Node),
    Arrow(Node, Node),
}

impl View {
    /// Shows everything in the next frame.
    pub fn fit_soon(&mut self) {
        self.needs_fit = true;
        self.connecting = None;
        self.choice = None;
        self.dragged = None;
    }

    pub fn is_connecting(&self) -> bool {
        self.connecting.is_some()
    }

    fn fit(&mut self, area: Rect, nodes: &[(Node, Vec2)]) {
        if !std::mem::take(&mut self.needs_fit) {
            return;
        }
        let points = nodes.iter().map(|(_, position)| *position);
        let start = (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY));
        let (min, max) = points.fold(start, |(min, max), p| (min.min(p), max.max(p + NODE)));
        self.center = (min + max) / 2.0;
        let size = max - min + vec2(40.0, 60.0);
        let zoom = (area.width() / size.x).min(area.height() / size.y);
        self.zoom = zoom.clamp(0.45, 1.0);
    }

    fn to_screen(&self, area: Rect, point: Vec2) -> Pos2 {
        area.center() + (point - self.center) * self.zoom
    }

    fn to_graph(&self, area: Rect, point: Pos2) -> Vec2 {
        (point - area.center()) / self.zoom + self.center
    }

    fn rect(&self, area: Rect, position: Vec2) -> Rect {
        Rect::from_min_size(self.to_screen(area, position), NODE * self.zoom)
    }

    fn navigate(&mut self, ui: &Ui, area: Rect, response: &Response) {
        if response.dragged_by(PointerButton::Middle) {
            self.center -= response.drag_delta() / self.zoom;
        }
        if let Some(pointer) = response.hover_pos() {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let factor = (scroll * 0.003).exp() * zoom;
            if factor != 1.0 {
                let before = self.to_graph(area, pointer);
                self.zoom = (self.zoom * factor).clamp(0.2, 2.0);
                self.center += before - self.to_graph(area, pointer);
            }
        }
    }
}

/// All transitions between two nodes, which have one arrow.
struct Arrow {
    from: Node,
    to: Node,
    /// The different sources and targets. Boxes with more in them can have several.
    pairs: Vec<(TransitionSource, TransitionTarget)>,
    /// 0 for the way to the default state.
    count: usize,
    start: Pos2,
    end: Pos2,
}

impl AnimatorWindow {
    pub(super) fn graph(
        &mut self,
        ui: &mut Ui,
        assets: &AssetLibrary,
        live: Option<&Live>,
        has_keys: bool,
    ) {
        let area = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(area, Sense::click_and_drag());
        let nodes = nodes(&self.data.layers[self.layer], self.machine);
        self.view.fit(area, &nodes);
        self.view.navigate(ui, area, &response);
        self.paint_grid(ui, area);

        let arrows = self.arrows(area, &nodes);
        let pointer = ui.input(|input| input.pointer.latest_pos());
        let hit = |pointer: Pos2| {
            let node = nodes
                .iter()
                .rev()
                .find(|(_, position)| self.view.rect(area, *position).contains(pointer));
            if let Some((node, _)) = node {
                return Some(Hit::Node(*node));
            }
            let arrow = arrows
                .iter()
                .find(|arrow| distance_to_line(pointer, arrow.start, arrow.end) < 6.0);
            arrow.map(|arrow| Hit::Arrow(arrow.from, arrow.to))
        };
        let hovered = response.hover_pos().and_then(hit);
        let pressed = ui.input(|input| input.pointer.press_origin()).and_then(hit);
        for arrow in &arrows {
            self.paint_arrow(ui, area, arrow, hovered, live);
        }
        if let (Some(source), Some(pointer)) = (self.view.connecting, pointer) {
            let from = nodes
                .iter()
                .find(|(node, _)| node.source(self.machine) == Some(source));
            if let Some((_, position)) = from {
                let start = self.view.rect(area, *position).center();
                let stroke = Stroke::new(2.0, theme::ACCENT);
                ui.painter_at(area).line_segment([start, pointer], stroke);
            }
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        for (node, position) in &nodes {
            self.paint_node(ui, area, *node, *position, hovered, assets, live);
        }
        let is_empty =
            |(node, _): &(Node, Vec2)| !matches!(node, Node::State(_) | Node::Machine(_));
        if nodes.iter().all(is_empty) {
            let text = "Drag clips here, or right-click to create a state.";
            let below = pos2(area.center().x, area.bottom() - 24.0);
            let font = FontId::proportional(12.0);
            ui.painter_at(area)
                .text(below, Align2::CENTER_CENTER, text, font, theme::TEXT_WEAK);
        }

        self.drop_clips(ui, area, &response, assets);
        if response.drag_started_by(PointerButton::Primary)
            && let Some(Hit::Node(node)) = pressed
            && let Some(pointer) = pointer
            && let Some((_, position)) = nodes.iter().find(|(other, _)| *other == node)
        {
            self.click(Some(Hit::Node(node)), &arrows);
            self.view.dragged = Some((node, self.view.to_graph(area, pointer) - *position));
        }
        if let (Some((node, offset)), Some(pointer)) = (self.view.dragged, pointer) {
            let position = self.view.to_graph(area, pointer) - offset;
            let position = (position / GRID * 2.0).round() * GRID / 2.0;
            if let Some(target) = node.position(&mut self.data.layers[self.layer], self.machine) {
                *target = position.into();
            }
        }
        if !ui.input(|input| input.pointer.any_down()) {
            self.view.dragged = None;
        }
        if response.clicked() {
            match (self.view.connecting.take(), hovered) {
                (Some(source), Some(Hit::Node(node))) => {
                    let at = pointer.unwrap_or(area.center());
                    self.connect_to(source, node, at);
                }
                (Some(_), _) => {}
                (None, hit) => self.click(hit, &arrows),
            }
        }
        if response.double_clicked() {
            match hovered {
                Some(Hit::Node(Node::Machine(id))) => self.open_machine(id),
                Some(Hit::Node(Node::Up)) => {
                    let layer = &self.data.layers[self.layer];
                    let parent = layer.machine(self.machine).map_or(TOP, |m| m.parent);
                    self.open_machine(parent);
                }
                _ => {}
            }
        }
        if response.secondary_clicked() {
            self.view.connecting = None;
            self.click(hovered, &arrows);
            let at = response.interact_pointer_pos().unwrap_or(area.center());
            self.view.menu = (hovered, self.view.to_graph(area, at));
        }
        response.context_menu(|ui| self.menu(ui));
        self.choose_target(ui);
        if has_keys {
            let (delete, escape) = ui.input_mut(|input| {
                (
                    input.consume_key(Modifiers::NONE, Key::Delete),
                    input.key_pressed(Key::Escape),
                )
            });
            if escape {
                self.view.connecting = None;
                self.view.choice = None;
            }
            if delete {
                self.delete_selection();
            }
        }
    }

    fn click(&mut self, hit: Option<Hit>, arrows: &[Arrow]) {
        self.selection = match hit {
            Some(Hit::Node(Node::State(id))) => Selection::State(id),
            Some(Hit::Node(Node::Machine(id))) => Selection::Machine(id),
            Some(Hit::Arrow(from, to)) => {
                let arrow = arrows.iter().find(|a| (a.from, a.to) == (from, to));
                let pairs = arrow.map_or(&[][..], |arrow| &arrow.pairs);
                let current = match self.selection {
                    Selection::Transition(from, to, _) => {
                        pairs.iter().position(|pair| *pair == (from, to))
                    }
                    _ => None,
                };
                // Another click shows the next one.
                let next = current.map_or(0, |index| index + 1);
                match (current, pairs.len()) {
                    (Some(_), 1) | (_, 0) => return,
                    (_, count) => {
                        let (from, to) = pairs[next % count];
                        Selection::Transition(from, to, 0)
                    }
                }
            }
            _ => Selection::Layer,
        };
    }

    /// Shows the inside of a state machine, or that of the layer.
    pub(super) fn open_machine(&mut self, id: MachineId) {
        self.machine = id;
        self.selection = Selection::Layer;
        self.view.fit_soon();
    }

    /// Makes a transition to a box. The user has to choose if there is more than one thing in
    /// it.
    fn connect_to(&mut self, from: TransitionSource, node: Node, at: Pos2) {
        let layer = &self.data.layers[self.layer];
        let is_entry = matches!(
            from,
            TransitionSource::Entry | TransitionSource::MachineEntry(_)
        );
        let inside: Box<dyn Fn(MachineId) -> bool> = match node {
            Node::Entry | Node::Any => return,
            Node::Exit if is_entry || from == TransitionSource::Any => return,
            Node::Exit => return self.connect(from, TransitionTarget::Exit),
            Node::State(id) => return self.connect(from, TransitionTarget::State(id)),
            Node::Machine(id) if is_entry => {
                return self.connect(from, TransitionTarget::Machine(id));
            }
            Node::Up if is_entry => return,
            Node::Machine(id) => Box::new(move |other| other != TOP && layer.is_inside(other, id)),
            Node::Up => {
                let open = self.machine;
                Box::new(move |other| other == TOP || !layer.is_inside(other, open))
            }
        };
        let machines = layer.machines.iter().filter(|machine| inside(machine.id));
        let machines = machines.map(|machine| {
            let mut names: Vec<_> = layer.machines_above(machine.id).map(|m| &*m.name).collect();
            names.reverse();
            let name = format!("{} (its entry)", names.join("."));
            (name, TransitionTarget::Machine(machine.id))
        });
        let states = layer.states.iter().filter(|state| inside(state.machine));
        let states = states.map(|state| {
            let name = layer.full_name(state);
            let name = name.split_once('.').map_or(&*name, |(_, rest)| rest);
            (name.to_owned(), TransitionTarget::State(state.id))
        });
        let targets: Vec<_> = machines.chain(states).collect();
        drop(inside);
        if let [(_, target)] = targets[..] {
            self.connect(from, target);
            return;
        }
        self.view.choice = Some(Choice { from, targets, at });
    }

    fn choose_target(&mut self, ui: &Ui) {
        let Some(choice) = &self.view.choice else {
            return;
        };
        let from = choice.from;
        let mut chosen = None;
        let area = egui::Area::new(ui.id().with("transition target"))
            .order(egui::Order::Foreground)
            .fixed_pos(choice.at)
            .constrain(true)
            .show(ui.ctx(), |ui| {
                egui::Frame::menu(ui.style()).show(ui, |ui| {
                    theme::style_menu(ui);
                    ui.weak("The transition leads to");
                    egui::ScrollArea::vertical()
                        .max_height(260.0)
                        .show(ui, |ui| {
                            for (name, target) in &choice.targets {
                                if theme::menu_item(ui, name, false).clicked() {
                                    chosen = Some(*target);
                                }
                            }
                        });
                });
            });
        let pressed = ui.input(|input| {
            let origin = input.pointer.interact_pos();
            origin.filter(|_| input.pointer.any_pressed())
        });
        let is_outside = pressed.is_some_and(|at| !area.response.rect.contains(at));
        if chosen.is_some() || is_outside {
            self.view.choice = None;
        }
        if let Some(target) = chosen {
            self.connect(from, target);
        }
    }

    fn connect(&mut self, from: TransitionSource, to: TransitionTarget) {
        let layer = &mut self.data.layers[self.layer];
        // Without a clip there is nothing to wait for.
        let has_clip = match from {
            TransitionSource::State(id) => layer
                .state(id)
                .is_some_and(|state| state.motion != Motion::None),
            _ => false,
        };
        let same = |t: &&Transition| t.from == from && t.to == to;
        let count = layer.transitions.iter().filter(same).count();
        layer.transitions.push(Transition {
            from,
            to,
            has_exit_time: has_clip,
            ..Transition::default()
        });
        self.selection = Selection::Transition(from, to, count);
    }

    pub(super) fn delete_selection(&mut self) {
        let layer = &mut self.data.layers[self.layer];
        match self.selection {
            Selection::Layer => {}
            Selection::State(id) => layer.remove_state(id),
            Selection::Machine(id) => layer.remove_machine(id),
            Selection::Transition(from, to, index) => {
                let mut matching = layer
                    .transitions
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.from == from && t.to == to);
                if let Some((position, _)) = matching.nth(index) {
                    layer.transitions.remove(position);
                }
            }
        }
        self.selection = Selection::Layer;
    }

    fn menu(&mut self, ui: &mut Ui) {
        theme::style_menu(ui);
        let (hit, place) = self.view.menu;
        let open = self.machine;
        let layer = &mut self.data.layers[self.layer];
        match hit {
            Some(Hit::Node(node)) => {
                if let Some(source) = node.source(open)
                    && theme::menu_entry(ui, icons::EXIT, theme::TEXT, "Make Transition").clicked()
                {
                    self.view.connecting = Some(source);
                    ui.close();
                }
                if let Node::Machine(id) = node {
                    if theme::menu_entry(ui, icons::SCENE, theme::TEXT, "Open").clicked() {
                        self.open_machine(id);
                        ui.close();
                        return;
                    }
                    if let Some(target) = move_menu(ui, layer, open, Some(id)) {
                        layer.move_machine(id, target);
                        self.selection = Selection::Layer;
                    }
                    let title = "Delete State Machine";
                    if theme::menu_entry(ui, icons::TRASH, theme::TEXT, title).clicked() {
                        self.delete_selection();
                        ui.close();
                    }
                    return;
                }
                let Node::State(id) = node else {
                    return;
                };
                if let Some(target) = move_menu(ui, layer, open, None) {
                    layer.move_state(id, target);
                    self.selection = Selection::Layer;
                }
                let is_default = layer.default_of(open) == id;
                ui.add_enabled_ui(!is_default, |ui| {
                    let title = "Set as Default";
                    if theme::menu_entry(ui, icons::CHECK, theme::TEXT, title).clicked() {
                        layer.set_default(open, id);
                        ui.close();
                    }
                });
                if theme::menu_entry(ui, icons::DUPLICATE, theme::TEXT, "Duplicate").clicked() {
                    if let Some(state) = layer.state(id).cloned() {
                        let [x, y] = state.position;
                        let new = layer.add_state_in(
                            open,
                            &state.name,
                            state.motion.clone(),
                            [x + GRID, y + NODE.y + GRID],
                        );
                        if let Some(copy) = layer.state_mut(new) {
                            let (name, position) = (copy.name.clone(), copy.position);
                            *copy = state;
                            (copy.id, copy.name, copy.position) = (new, name, position);
                        }
                        self.selection = Selection::State(new);
                    }
                    ui.close();
                }
                if theme::menu_entry(ui, icons::TRASH, theme::TEXT, "Delete State").clicked() {
                    self.delete_selection();
                    ui.close();
                }
            }
            Some(Hit::Arrow(..)) => {
                let title = "Delete Transition";
                if theme::menu_entry(ui, icons::TRASH, theme::TEXT, title).clicked() {
                    self.delete_selection();
                    ui.close();
                }
            }
            None => {
                let position = (place - NODE / 2.0).into();
                for (icon, title, name, motion) in [
                    (icons::CLIP, "Create State", "New State", Motion::None),
                    (
                        icons::LAYOUT,
                        "Create Blend Tree",
                        "Blend Tree",
                        Motion::BlendTree(BlendTree::default()),
                    ),
                ] {
                    if theme::menu_entry(ui, icon, kind::ANIMATION, title).clicked() {
                        let id = layer.add_state_in(open, name, motion, position);
                        self.selection = Selection::State(id);
                        ui.close();
                    }
                }
                let title = "Create Sub-State Machine";
                if theme::menu_entry(ui, icons::ANIMATOR, kind::ANIMATION, title).clicked() {
                    let id = layer.add_machine(open, "New State Machine", position);
                    self.selection = Selection::Machine(id);
                    ui.close();
                }
            }
        }
    }

    /// Makes states from clips that are dragged here from the Project window.
    fn drop_clips(&mut self, ui: &Ui, area: Rect, response: &Response, assets: &AssetLibrary) {
        if response.dnd_hover_payload::<DraggedClip>().is_some() {
            let stroke = Stroke::new(2.0, theme::SELECTION_OUTLINE);
            ui.painter()
                .rect_stroke(area, 0.0, stroke, StrokeKind::Inside);
        }
        let Some(first) = released::<DraggedClip>(response) else {
            return;
        };
        let clips = DraggedGroup::with(ui, first.0, |group| &group.clips);
        let at = ui.input(|input| input.pointer.latest_pos());
        let mut place = self.view.to_graph(area, at.unwrap_or(area.center())) - NODE / 2.0;
        for clip in clips {
            let name = assets.clip(clip).map_or("State", |clip| &clip.name);
            let layer = &mut self.data.layers[self.layer];
            let motion = Motion::Clip(clip);
            let id = layer.add_state_in(self.machine, name, motion, place.into());
            self.selection = Selection::State(id);
            place.y += NODE.y + GRID;
        }
    }

    // Painting

    fn paint_grid(&self, ui: &Ui, area: Rect) {
        let painter = ui.painter_at(area);
        painter.rect_filled(area, 0.0, theme::INPUT);
        for (step, color) in [(GRID, theme::SIDEBAR), (GRID * 5.0, theme::WINDOW)] {
            if step * self.view.zoom < 8.0 {
                continue;
            }
            let min = self.view.to_graph(area, area.min) / step;
            let max = self.view.to_graph(area, area.max) / step;
            let stroke = Stroke::new(1.0, color);
            for index in min.x.ceil() as i32..=max.x.floor() as i32 {
                let x = self.view.to_screen(area, vec2(index as f32 * step, 0.0)).x;
                painter.vline(x, area.y_range(), stroke);
            }
            for index in min.y.ceil() as i32..=max.y.floor() as i32 {
                let y = self.view.to_screen(area, vec2(0.0, index as f32 * step)).y;
                painter.hline(area.x_range(), y, stroke);
            }
        }
    }

    fn arrows(&self, area: Rect, nodes: &[(Node, Vec2)]) -> Vec<Arrow> {
        let layer = &self.data.layers[self.layer];
        let center = |node: Node| {
            let (_, position) = nodes.iter().find(|(other, _)| *other == node)?;
            Some(self.view.rect(area, *position).center())
        };
        let mut arrows: Vec<Arrow> = Vec::new();
        // The way to the default state is no transition, but looks like one.
        let default = Transition {
            from: TransitionSource::entry_of(self.machine),
            to: TransitionTarget::State(layer.default_of(self.machine)),
            ..Transition::default()
        };
        for (index, transition) in layer.transitions.iter().chain([&default]).enumerate() {
            let Some((from, to)) = Node::ends(layer, self.machine, transition) else {
                continue;
            };
            let pair = (transition.from, transition.to);
            let count = usize::from(index < layer.transitions.len());
            let same = arrows.iter_mut().find(|a| a.from == from && a.to == to);
            if let Some(arrow) = same {
                arrow.count += count;
                if !arrow.pairs.contains(&pair) {
                    arrow.pairs.push(pair);
                }
                continue;
            }
            let (Some(start), Some(end)) = (center(from), center(to)) else {
                continue;
            };
            // Beside each other for both directions.
            let side = (end - start).normalized().rot90() * 7.0 * self.view.zoom;
            arrows.push(Arrow {
                from,
                to,
                pairs: vec![pair],
                count,
                start: start + side,
                end: end + side,
            });
        }
        arrows
    }

    fn paint_arrow(
        &self,
        ui: &Ui,
        area: Rect,
        arrow: &Arrow,
        hovered: Option<Hit>,
        live: Option<&Live>,
    ) {
        let is_selected = matches!(self.selection, Selection::Transition(from, to, _)
            if arrow.pairs.contains(&(from, to)));
        let layer = &self.data.layers[self.layer];
        let node_of = |id: StateId| Node::of_state(layer, self.machine, id);
        let is_active = live
            .and_then(|live| live.layers.get(self.layer))
            .is_some_and(|live| {
                let current = live.current.and_then(|c| node_of(c.state));
                let next = live.next.and_then(|(next, _)| node_of(next.state));
                next == Some(arrow.to)
                    && (current == Some(arrow.from)
                        || (arrow.from == Node::Any && current != Some(arrow.to)))
            });
        let color = if is_selected || is_active {
            theme::ACCENT
        } else if arrow.count == 0 {
            DEFAULT
        } else if hovered == Some(Hit::Arrow(arrow.from, arrow.to)) {
            theme::TEXT_STRONG
        } else {
            theme::TEXT_WEAK
        };
        let painter = ui.painter_at(area);
        let width = if is_active { 3.0 } else { 1.8 };
        if arrow.start.distance(arrow.end) < 20.0 {
            // From a state to itself.
            let center = arrow.start + vec2(0.0, -NODE.y * 0.5 * self.view.zoom);
            painter.circle_stroke(center, 14.0 * self.view.zoom, Stroke::new(width, color));
            return;
        }
        painter.line_segment([arrow.start, arrow.end], Stroke::new(width, color));
        let middle = arrow.start + (arrow.end - arrow.start) * 0.5;
        let forward = (arrow.end - arrow.start).normalized();
        let size = 6.0 * self.view.zoom.max(0.6);
        // As many heads as there are transitions, but not more than three.
        let heads = arrow.count.clamp(1, 3);
        for index in 0..heads {
            let offset = (index as f32 - (heads - 1) as f32 / 2.0) * size * 1.8;
            let at = middle + forward * offset;
            let points = vec![
                at + forward * size,
                at - forward * size + forward.rot90() * size,
                at - forward * size - forward.rot90() * size,
            ];
            painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "all of them are different things"
    )]
    fn paint_node(
        &self,
        ui: &Ui,
        area: Rect,
        node: Node,
        position: Vec2,
        hovered: Option<Hit>,
        assets: &AssetLibrary,
        live: Option<&Live>,
    ) {
        let rect = self.view.rect(area, position);
        if !rect.intersects(area) {
            return;
        }
        let layer = &self.data.layers[self.layer];
        let state = match node {
            Node::State(id) => layer.state(id),
            _ => None,
        };
        let machine = match node {
            Node::Machine(id) => layer.machine(id),
            _ => None,
        };
        let default = layer.default_of(self.machine);
        let above = layer.machine(self.machine).map_or(TOP, |m| m.parent);
        let above = layer.machine(above).map_or(&layer.name, |m| &m.name);
        let up = format!("(Up) {above}");
        let (color, title) = match (node, state) {
            (Node::Entry, _) => (ENTRY, "Entry"),
            (Node::Any, _) => (ANY, "Any State"),
            (Node::Exit, _) => (EXIT, "Exit"),
            (Node::Up, _) => (MACHINE, up.as_str()),
            (Node::Machine(_), _) => (MACHINE, machine.map_or("", |m| m.name.as_str())),
            (_, Some(state)) if state.id == default => (DEFAULT, state.name.as_str()),
            (_, Some(state)) => (theme::DIVIDER, state.name.as_str()),
            _ => return,
        };
        let painter = ui.painter_at(area);
        let zoom = self.view.zoom;
        let is_machine = matches!(node, Node::Up | Node::Machine(_));
        let corner = if is_machine { 14.0 } else { theme::CORNER } * zoom;
        painter.rect_filled(rect, corner, color);
        let is_selected = match node {
            Node::State(id) => self.selection == Selection::State(id),
            Node::Machine(id) => self.selection == Selection::Machine(id),
            _ => false,
        };
        let outline = if is_selected {
            Stroke::new(2.0, theme::ACCENT)
        } else if hovered == Some(Hit::Node(node)) {
            Stroke::new(1.0, theme::TEXT_STRONG)
        } else {
            Stroke::new(1.0, theme::BORDER)
        };
        painter.rect_stroke(rect, corner, outline, StrokeKind::Outside);
        let subtitle = state.map(|state| match &state.motion {
            Motion::None => "No clip".to_owned(),
            Motion::Clip(clip) => assets
                .clip(*clip)
                .map_or_else(|| "Missing clip".to_owned(), |clip| clip.name.clone()),
            Motion::BlendTree(tree) => format!("Blend of {} clips", tree.children.len()),
        });
        let subtitle = subtitle.or_else(|| {
            let id = machine?.id;
            let states = layer.states.iter();
            let count = states.filter(|s| layer.is_inside(s.machine, id)).count();
            Some(match count {
                1 => "1 state".to_owned(),
                count => format!("{count} states"),
            })
        });
        let has_subtitle = subtitle.as_deref().is_some_and(|text| text != title);
        let clipped = ui.painter_at(area.intersect(rect.shrink(3.0)));
        let y = if has_subtitle { -6.0 } else { 0.0 };
        clipped.text(
            rect.center() + vec2(0.0, y * zoom),
            Align2::CENTER_CENTER,
            title,
            FontId::proportional(13.0 * zoom),
            Color32::WHITE,
        );
        if has_subtitle && zoom > 0.5 {
            clipped.text(
                rect.center() + vec2(0.0, 8.0 * zoom),
                Align2::CENTER_CENTER,
                subtitle.unwrap_or_default(),
                FontId::proportional(10.0 * zoom),
                Color32::from_white_alpha(170),
            );
        }
        let Some(live) = live.and_then(|live| live.layers.get(self.layer)) else {
            return;
        };
        if is_machine {
            let playing = live.next.map(|(next, _)| next).or(live.current);
            let playing = playing.and_then(|p| Node::of_state(layer, self.machine, p.state));
            if playing == Some(node) {
                let stroke = Stroke::new(2.0, theme::ACCENT);
                painter.rect_stroke(rect, corner, stroke, StrokeKind::Outside);
            }
            return;
        }
        let Some(state) = state else {
            return;
        };
        let current = live.current.filter(|playing| playing.state == state.id);
        let next = live.next.map(|(next, _)| next);
        let next = next.filter(|playing| playing.state == state.id);
        if let Some(playing) = current.or(next) {
            let part = playing.time.rem_euclid(1.0);
            let part = if playing.time > 0.0 && part == 0.0 {
                1.0
            } else {
                part
            };
            let bar = Rect::from_min_size(
                pos2(rect.left(), rect.bottom() - 4.0 * zoom),
                vec2(rect.width() * part, 4.0 * zoom),
            );
            painter.rect_filled(bar, 1.0, theme::ACCENT);
            let stroke = Stroke::new(2.0, theme::ACCENT);
            painter.rect_stroke(rect, corner, stroke, StrokeKind::Outside);
        }
    }
}

/// The state machine into which the user wants to move something that is in `open`.
fn move_menu(
    ui: &mut Ui,
    layer: &Layer,
    open: MachineId,
    moved: Option<MachineId>,
) -> Option<MachineId> {
    let can_be_moved = |target: MachineId| {
        target != open && moved.is_none_or(|moved| target == TOP || !layer.is_inside(target, moved))
    };
    let mut targets: Vec<(MachineId, String)> = Vec::new();
    targets.push((TOP, layer.name.clone()));
    targets.extend(layer.machines.iter().map(|machine| {
        let mut names: Vec<_> = layer.machines_above(machine.id).map(|m| &*m.name).collect();
        names.reverse();
        (machine.id, names.join("."))
    }));
    targets.retain(|(id, _)| can_be_moved(*id));
    if targets.is_empty() {
        return None;
    }
    let mut chosen = None;
    ui.menu_button("Move To", |ui| {
        theme::style_menu(ui);
        for (id, name) in &targets {
            if theme::menu_item(ui, name, false).clicked() {
                chosen = Some(*id);
                ui.close();
            }
        }
    });
    chosen
}

fn nodes(layer: &Layer, open: MachineId) -> Vec<(Node, Vec2)> {
    let mut nodes = match layer.machine(open) {
        None => vec![
            (Node::Entry, layer.entry_position.into()),
            (Node::Any, layer.any_position.into()),
            (Node::Exit, layer.exit_position.into()),
        ],
        Some(machine) => vec![
            (Node::Entry, machine.entry_position.into()),
            (Node::Any, machine.any_position.into()),
            (Node::Exit, machine.exit_position.into()),
            (Node::Up, machine.up_position.into()),
        ],
    };
    let machines = layer.machines.iter().filter(|m| m.parent == open);
    nodes.extend(machines.map(|m| (Node::Machine(m.id), m.position.into())));
    let states = layer.states.iter().filter(|state| state.machine == open);
    nodes.extend(states.map(|state| (Node::State(state.id), state.position.into())));
    nodes
}

fn distance_to_line(point: Pos2, start: Pos2, end: Pos2) -> f32 {
    let line = end - start;
    let length = line.length_sq();
    if length <= 0.0 {
        return point.distance(start);
    }
    let part = ((point - start).dot(line) / length).clamp(0.0, 1.0);
    point.distance(start + line * part)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_lead_to_the_boxes_that_are_seen() {
        let mut layer = Layer::default();
        let idle = layer.add_state("Idle", Motion::None, [0.0; 2]);
        let fight = layer.add_machine(TOP, "Fight", [0.0; 2]);
        let combo = layer.add_machine(fight, "Combo", [0.0; 2]);
        let jab = layer.add_state_in(fight, "Jab", Motion::None, [0.0; 2]);
        let hook = layer.add_state_in(combo, "Hook", Motion::None, [0.0; 2]);
        use TransitionSource as From;
        use TransitionTarget as To;
        let ends = |open, from, to| {
            let transition = Transition {
                from,
                to,
                ..Default::default()
            };
            Node::ends(&layer, open, &transition)
        };
        let (deep, up) = (From::State(idle), To::State(hook));
        let idle_node = Node::State(idle);
        assert_eq!(ends(TOP, deep, up), Some((idle_node, Node::Machine(fight))));
        assert_eq!(
            ends(fight, deep, up),
            Some((Node::Up, Node::Machine(combo)))
        );
        assert_eq!(ends(combo, deep, up), Some((Node::Up, Node::State(hook))));
        // Inside of a box.
        let inner = (From::State(jab), To::State(hook));
        assert_eq!(ends(TOP, inner.0, inner.1), None);
        let jab_node = Node::State(jab);
        assert_eq!(
            ends(fight, inner.0, inner.1),
            Some((jab_node, Node::Machine(combo)))
        );
        assert_eq!(
            ends(fight, From::State(jab), To::Exit),
            Some((jab_node, Node::Exit))
        );
        assert_eq!(ends(TOP, From::State(jab), To::Exit), None);
        // A state can lead to itself.
        assert_eq!(
            ends(TOP, deep, To::State(idle)),
            Some((idle_node, idle_node))
        );
        // The entry of a state machine is only seen there.
        let entry = From::MachineEntry(fight);
        assert_eq!(
            ends(fight, entry, To::State(jab)),
            Some((Node::Entry, jab_node))
        );
        assert_eq!(ends(TOP, entry, To::State(jab)), None);
        assert_eq!(ends(fight, From::Entry, To::State(idle)), None);
        assert_eq!(ends(fight, From::Any, To::State(idle)), None);
        let left = ends(TOP, From::Machine(fight), To::Exit);
        assert_eq!(left, Some((Node::Machine(fight), Node::Exit)));
        assert_eq!(nodes(&layer, fight).len(), 6);
    }
}
