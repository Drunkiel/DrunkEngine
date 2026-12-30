//! The states as boxes, with arrows for the transitions.

use egui::{
    Align2, Color32, CursorIcon, FontId, Key, Modifiers, PointerButton, Pos2, Rect, Response,
    Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use engine_editor::{
    engine_assets::{
        AssetLibrary,
        animation::{BlendTree, Layer, Motion, Transition, TransitionSource, TransitionTarget},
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
const DEFAULT: Color32 = Color32::from_rgb(0xb8, 0x72, 0x28);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Node {
    Entry,
    Any,
    Exit,
    State(u32),
}

impl Node {
    fn of_source(source: TransitionSource) -> Self {
        match source {
            TransitionSource::Entry => Self::Entry,
            TransitionSource::Any => Self::Any,
            TransitionSource::State(id) => Self::State(id),
        }
    }

    fn of_target(target: TransitionTarget) -> Self {
        match target {
            TransitionTarget::Exit => Self::Exit,
            TransitionTarget::State(id) => Self::State(id),
        }
    }

    fn source(self) -> Option<TransitionSource> {
        match self {
            Self::Entry => Some(TransitionSource::Entry),
            Self::Any => Some(TransitionSource::Any),
            Self::State(id) => Some(TransitionSource::State(id)),
            Self::Exit => None,
        }
    }

    fn target(self) -> Option<TransitionTarget> {
        match self {
            Self::Exit => Some(TransitionTarget::Exit),
            Self::State(id) => Some(TransitionTarget::State(id)),
            Self::Entry | Self::Any => None,
        }
    }

    fn position(self, layer: &mut Layer) -> Option<&mut [f32; 2]> {
        match self {
            Self::Entry => Some(&mut layer.entry_position),
            Self::Any => Some(&mut layer.any_position),
            Self::Exit => Some(&mut layer.exit_position),
            Self::State(id) => layer.state_mut(id).map(|state| &mut state.position),
        }
    }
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
            menu: (None, Vec2::ZERO),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Node(Node),
    Arrow(TransitionSource, TransitionTarget),
}

impl View {
    /// Shows everything in the next frame.
    pub fn fit_soon(&mut self) {
        self.needs_fit = true;
        self.connecting = None;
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
    from: TransitionSource,
    to: TransitionTarget,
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
        let nodes = nodes(&self.data.layers[self.layer]);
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
            let from = Node::of_source(source);
            if let Some((_, position)) = nodes.iter().find(|(node, _)| *node == from) {
                let start = self.view.rect(area, *position).center();
                let stroke = Stroke::new(2.0, theme::ACCENT);
                ui.painter_at(area).line_segment([start, pointer], stroke);
            }
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        for (node, position) in &nodes {
            self.paint_node(ui, area, *node, *position, hovered, assets, live);
        }
        if nodes.len() == 3 {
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
            self.click(hit_of(node));
            self.view.dragged = Some((node, self.view.to_graph(area, pointer) - *position));
        }
        if let (Some((node, offset)), Some(pointer)) = (self.view.dragged, pointer) {
            let position = self.view.to_graph(area, pointer) - offset;
            let position = (position / GRID * 2.0).round() * GRID / 2.0;
            if let Some(target) = node.position(&mut self.data.layers[self.layer]) {
                *target = position.into();
            }
        }
        if !ui.input(|input| input.pointer.any_down()) {
            self.view.dragged = None;
        }
        if response.clicked() {
            match (self.view.connecting.take(), hovered) {
                (Some(source), Some(Hit::Node(node))) => self.connect(source, node),
                (Some(_), _) => {}
                (None, hit) => self.click(hit),
            }
        }
        if response.secondary_clicked() {
            self.view.connecting = None;
            self.click(hovered);
            let at = response.interact_pointer_pos().unwrap_or(area.center());
            self.view.menu = (hovered, self.view.to_graph(area, at));
        }
        response.context_menu(|ui| self.menu(ui));
        if has_keys {
            let (delete, escape) = ui.input_mut(|input| {
                (
                    input.consume_key(Modifiers::NONE, Key::Delete),
                    input.key_pressed(Key::Escape),
                )
            });
            if escape {
                self.view.connecting = None;
            }
            if delete {
                self.delete_selection();
            }
        }
    }

    fn click(&mut self, hit: Option<Hit>) {
        self.selection = match hit {
            Some(Hit::Node(Node::State(id))) => Selection::State(id),
            Some(Hit::Arrow(from, to)) => match self.selection {
                Selection::Transition(old_from, old_to, _) if (old_from, old_to) == (from, to) => {
                    return;
                }
                _ => Selection::Transition(from, to, 0),
            },
            _ => Selection::Layer,
        };
    }

    fn connect(&mut self, from: TransitionSource, node: Node) {
        let Some(to) = node.target() else {
            return;
        };
        if from == TransitionSource::Entry && to == TransitionTarget::Exit {
            return;
        }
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
        let layer = &mut self.data.layers[self.layer];
        match hit {
            Some(Hit::Node(node)) => {
                if let Some(source) = node.source()
                    && theme::menu_entry(ui, icons::EXIT, theme::TEXT, "Make Transition").clicked()
                {
                    self.view.connecting = Some(source);
                    ui.close();
                }
                let Node::State(id) = node else {
                    return;
                };
                let is_default = layer.default_state == id;
                ui.add_enabled_ui(!is_default, |ui| {
                    let title = "Set as Default";
                    if theme::menu_entry(ui, icons::CHECK, theme::TEXT, title).clicked() {
                        layer.default_state = id;
                        ui.close();
                    }
                });
                if theme::menu_entry(ui, icons::DUPLICATE, theme::TEXT, "Duplicate").clicked() {
                    if let Some(state) = layer.state(id).cloned() {
                        let [x, y] = state.position;
                        let new = layer.add_state(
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
                        let id = layer.add_state(name, motion, position);
                        self.selection = Selection::State(id);
                        ui.close();
                    }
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
            let id = layer.add_state(name, Motion::Clip(clip), place.into());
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
            from: TransitionSource::Entry,
            to: TransitionTarget::State(layer.default_state),
            ..Transition::default()
        };
        for (index, transition) in layer.transitions.iter().chain([&default]).enumerate() {
            let (from, to) = (transition.from, transition.to);
            let same = arrows.iter_mut().find(|a| a.from == from && a.to == to);
            if let Some(arrow) = same {
                arrow.count += usize::from(index < layer.transitions.len());
                continue;
            }
            let ends = (center(Node::of_source(from)), center(Node::of_target(to)));
            let (Some(start), Some(end)) = ends else {
                continue;
            };
            // Beside each other for both directions.
            let side = (end - start).normalized().rot90() * 7.0 * self.view.zoom;
            arrows.push(Arrow {
                from,
                to,
                count: usize::from(index < layer.transitions.len()),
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
            if (from, to) == (arrow.from, arrow.to));
        let is_active = live
            .and_then(|live| live.layers.get(self.layer))
            .is_some_and(|layer| {
                let current = layer.current.map(|c| TransitionSource::State(c.state));
                let next = layer.next.map(|(n, _)| TransitionTarget::State(n.state));
                next == Some(arrow.to)
                    && (current == Some(arrow.from) || arrow.from == TransitionSource::Any)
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
        let (color, title) = match (node, state) {
            (Node::Entry, _) => (ENTRY, "Entry"),
            (Node::Any, _) => (ANY, "Any State"),
            (Node::Exit, _) => (EXIT, "Exit"),
            (_, Some(state)) if state.id == layer.default_state => (DEFAULT, state.name.as_str()),
            (_, Some(state)) => (theme::DIVIDER, state.name.as_str()),
            _ => return,
        };
        let painter = ui.painter_at(area);
        let zoom = self.view.zoom;
        let corner = theme::CORNER * zoom;
        painter.rect_filled(rect, corner, color);
        let is_selected = state.is_some_and(|s| self.selection == Selection::State(s.id));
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
        let Some((live, state)) = live.and_then(|l| l.layers.get(self.layer)).zip(state) else {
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

fn hit_of(node: Node) -> Option<Hit> {
    Some(Hit::Node(node))
}

fn nodes(layer: &Layer) -> Vec<(Node, Vec2)> {
    let mut nodes = vec![
        (Node::Entry, layer.entry_position.into()),
        (Node::Any, layer.any_position.into()),
        (Node::Exit, layer.exit_position.into()),
    ];
    let states = layer.states.iter();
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
