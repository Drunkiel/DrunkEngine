//! Reactions of user interfaces to the player.
//!
//! [`update`] is called once per frame of the running game. It finds what is under the
//! pointer, moves the selection, and lets buttons, sliders and toggles react. What happened
//! is returned as [`UiMessage`]s, which scripts receive.
//!
//! Nothing of this is stored in components, so it is neither saved nor part of Undo.

use std::collections::HashMap;

use bevy_ecs::{entity::Entity, hierarchy::ChildOf, resource::Resource, world::World};
use glam::{Vec2, Vec3, vec2};

use super::{
    Button, Canvas, Element, Image, Layout, NavigationMode, RenderMode, Selectable, Slider, Text,
    Toggle, layout_canvas,
};
use crate::{
    ObjectId, Scene,
    assets::SortingLayers,
    components::Color,
    input::EventSystem,
    picking::Ray,
    render::{ViewPoint, is_below_canvas},
};

/// The pointer has to move this many pixels with a pressed button to drag something.
const DRAG_THRESHOLD: f32 = 10.0;

/// Clicks within this time in seconds count as a double click.
const DOUBLE_CLICK_TIME: f64 = 0.3;

/// Directions count from here, so that a stick has to be moved clearly.
const NAVIGATION_THRESHOLD: f32 = 0.6;
/// Seconds until a held direction moves the selection again, and from then on.
const NAVIGATION_DELAY: f64 = 0.5;
const NAVIGATION_INTERVAL: f64 = 0.1;

/// The part of a slider that a direction moves it by.
const SLIDER_STEP: f32 = 0.1;

/// A button of the mouse.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PointerButton {
    /// Since the last frame.
    pub pressed: bool,
    pub released: bool,
}

/// What the player does in one frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct UiInput {
    /// In pixels from the bottom left corner. `None` if it is somewhere else.
    pub pointer: Option<Vec2>,
    /// The left, right and middle one.
    pub buttons: [PointerButton; 3],
    pub scroll: Vec2,
    /// X points right and Y up.
    pub direction: Vec2,
    pub submit: bool,
    pub cancel: bool,
    /// Seconds since the game started, and since the last frame. The time scale has no effect.
    pub time: f64,
    pub delta: f32,
}

/// The kinds of messages. The numbers are known to C#, see `ui.cs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum UiMessageKind {
    PointerEnter = 0,
    PointerExit = 1,
    PointerDown = 2,
    /// `other` is what is under the pointer now.
    PointerUp = 3,
    BeginDrag = 4,
    Drag = 5,
    EndDrag = 6,
    /// `other` is what was dragged.
    Drop = 7,
    Scroll = 8,
    Select = 9,
    Deselect = 10,
    Submit = 11,
    Cancel = 12,
    /// A button was clicked, or submitted.
    Clicked = 13,
    /// The player has changed a slider or toggle.
    ValueChanged = 14,
}

/// Something that happened to an element. Must match `UiMessage` in `Native.cs`.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct UiMessage {
    pub target: u64,
    pub other: u64,
    pub kind: UiMessageKind,
    /// 0 left, 1 right, 2 middle.
    pub button: i32,
    pub position: [f32; 2],
    pub press_position: [f32; 2],
    pub delta: [f32; 2],
    pub scroll: [f32; 2],
    pub click_count: i32,
    /// Of a slider, or 0 and 1 for a toggle.
    pub value: f32,
}

/// A pressed button of the mouse.
#[derive(Clone, Copy, Debug)]
struct Press {
    /// The element under the pointer. Handlers may be above it.
    hit: Option<ObjectId>,
    control: Option<ObjectId>,
    position: Vec2,
    is_dragging: bool,
    /// From the pointer to the handle of a slider, from 0 to 1.
    offset: f32,
    time: f64,
    clicks: i32,
}

/// A color on the way to another one.
#[derive(Clone, Copy, Debug)]
struct Fade {
    color: Color,
    target: Color,
    remaining: f32,
}

/// What the player is doing with the user interfaces of the running game.
#[derive(Resource, Default)]
pub struct UiState {
    /// The element under the pointer and those above it.
    hovered: Vec<ObjectId>,
    pointer: Vec2,
    presses: [Option<Press>; 3],
    last_press: Option<Press>,
    selected: Option<ObjectId>,
    was_started: bool,
    /// The last direction, and when it moves the selection again.
    direction: Vec2,
    next_move: f64,
    /// By the element that is colored.
    fades: HashMap<Entity, Fade>,
    messages: Vec<UiMessage>,
}

impl UiState {
    /// Begins without anything pressed or selected.
    pub fn start(world: &mut World) {
        world.insert_resource(Self::default());
    }

    /// Call when the game ends.
    pub fn stop(world: &mut World) {
        world.remove_resource::<Self>();
    }

    /// The element that the keyboard and gamepads use.
    pub fn selected(&self) -> Option<ObjectId> {
        self.selected
    }

    /// Whether an element is under the pointer.
    pub fn is_pointer_over(&self) -> bool {
        !self.hovered.is_empty()
    }

    /// Selects an element, or nothing. Scripts are told about it in the next frame.
    pub fn select(&mut self, id: Option<ObjectId>) {
        if self.selected == id {
            return;
        }
        if let Some(old) = std::mem::replace(&mut self.selected, id) {
            self.send(UiMessageKind::Deselect, old, |_| {});
        }
        if let Some(new) = id {
            self.send(UiMessageKind::Select, new, |_| {});
        }
    }

    fn send(&mut self, kind: UiMessageKind, target: ObjectId, fill: impl FnOnce(&mut UiMessage)) {
        let mut message = UiMessage {
            target: target.raw(),
            other: 0,
            kind,
            button: 0,
            position: self.pointer.to_array(),
            press_position: [0.0; 2],
            delta: [0.0; 2],
            scroll: [0.0; 2],
            click_count: 0,
            value: 0.0,
        };
        fill(&mut message);
        self.messages.push(message);
    }
}

/// The common part of a button, slider or toggle.
fn selectable(world: &World, entity: Entity) -> Option<Selectable> {
    let entity = world.get_entity(entity).ok()?;
    let button = entity.get::<Button>().map(Button::selectable);
    let slider = || entity.get::<Slider>().map(Slider::selectable);
    let toggle = || entity.get::<Toggle>().map(Toggle::selectable);
    button.or_else(slider).or_else(toggle)
}

/// The image that a control colors, and the color, which is multiplied with that of the
/// image.
pub(crate) fn tint(scene: &Scene, entity: Entity) -> Option<(Entity, Color)> {
    let world = scene.world();
    let selectable = selectable(world, entity)?;
    let graphic = graphic(scene, entity, &selectable);
    let state = world.get_resource::<UiState>();
    let color = match state.and_then(|state| state.fades.get(&graphic)) {
        Some(fade) => fade.color,
        None if selectable.interactable => selectable.normal_color,
        None => selectable.disabled_color,
    };
    Some((graphic, color))
}

fn graphic(scene: &Scene, entity: Entity, selectable: &Selectable) -> Entity {
    let target = selectable.target_graphic.get();
    target.and_then(|id| scene.entity(id)).unwrap_or(entity)
}

/// A canvas with its elements in the current frame.
struct PlacedCanvas {
    layout: Layout,
    /// From the pointer into the scene, or straight at the screen.
    ray: Option<Ray>,
}

impl PlacedCanvas {
    /// Where the pointer is in the plane of an element, relative to its pivot.
    fn local_pointer(&self, element: &Element) -> Option<Vec2> {
        let ray = self.ray?;
        let normal = element.matrix.transform_vector3(Vec3::Z);
        let center = element.matrix.w_axis.truncate();
        let distance = ray.hit_plane(center, normal.normalize_or(Vec3::Z))?;
        let inverse = element.matrix.inverse();
        let point = inverse.transform_point3(ray.at(distance)).truncate();
        point.is_finite().then_some(point)
    }

    /// The element in front under the pointer.
    fn hit(&self, world: &World) -> Option<Entity> {
        let ray = self.ray?;
        let mut elements = self.layout.elements.iter().rev();
        let element = elements.find(|element| {
            let image = world.get::<Image>(element.entity);
            let text = world.get::<Text>(element.entity);
            let is_target = image.is_some_and(|image| image.raycast_target)
                || text.is_some_and(|text| text.raycast_target);
            is_target
                && ray.hit_quad(element.corners()).is_some_and(|distance| {
                    let point = ray.at(distance).extend(1.0);
                    let planes = &self.layout.clips[element.clip];
                    planes.iter().all(|plane| plane.dot(point) >= 0.0)
                })
        })?;
        Some(element.entity)
    }
}

/// All canvases, those in front first.
fn place_canvases(
    scene: &Scene,
    pointer: Option<Vec2>,
    camera: Option<ViewPoint>,
    screen: Vec2,
) -> Vec<PlacedCanvas> {
    let world = scene.world();
    let layers = world.resource::<SortingLayers>();
    let mut canvases = Vec::new();
    scene.visit_active(|entity, matrix| {
        let Some(canvas) = world.get::<Canvas>(entity) else {
            return;
        };
        if is_below_canvas(world, entity) {
            return;
        }
        let (rank, depth) = match canvas.render_mode {
            RenderMode::ScreenSpace => (usize::MAX, 0.0),
            RenderMode::WorldSpace => {
                let position = matrix.w_axis.truncate();
                let depth = camera.map_or(0.0, |from| from.view.transform_point3(position).z);
                (layers.rank(&canvas.sorting_layer), depth)
            }
        };
        canvases.push((rank, canvas.order_in_layer, depth, entity, matrix));
    });
    // As in pictures; equal ones keep the order of the hierarchy.
    canvases.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then(b.2.total_cmp(&a.2)));
    let screen_ray = pointer.map(|pointer| Ray {
        // Far enough for elements that are turned.
        origin: pointer.extend(-1e5),
        direction: Vec3::Z,
    });
    let world_ray = pointer.zip(camera).map(|(pointer, from)| {
        let place = pointer / screen.max(Vec2::ONE);
        Ray::through_view(from.view, from.projection, vec2(place.x, 1.0 - place.y))
    });
    canvases
        .into_iter()
        .rev()
        .map(|(rank, _, _, entity, matrix)| PlacedCanvas {
            layout: layout_canvas(scene, entity, matrix, screen),
            ray: if rank == usize::MAX {
                screen_ray
            } else {
                world_ray
            },
        })
        .collect()
}

/// The object itself and everything above it.
fn with_parents(scene: &Scene, id: ObjectId) -> impl Iterator<Item = ObjectId> {
    std::iter::successors(Some(id), |id| scene.parent(*id))
}

/// The closest button, slider or toggle at or above an element.
fn control_above(scene: &Scene, id: ObjectId) -> Option<ObjectId> {
    let is_control = |id: &ObjectId| {
        let entity = scene.entity(*id);
        entity.is_some_and(|entity| selectable(scene.world(), entity).is_some())
    };
    with_parents(scene, id).find(is_control)
}

fn is_usable(scene: &Scene, id: ObjectId) -> bool {
    let entity = scene.entity(id);
    scene.is_active_in_hierarchy(id)
        && entity
            .and_then(|entity| selectable(scene.world(), entity))
            .is_some_and(|selectable| selectable.interactable)
}

/// Whether there are canvases, and whether any of them is in the world. Looking for them
/// this way does not visit all objects.
pub fn find_canvases(world: &mut World) -> (bool, bool) {
    let mut query = world.query::<&Canvas>();
    let is_in_world = |canvas: &Canvas| canvas.render_mode == RenderMode::WorldSpace;
    let has_any = query.iter(world).next().is_some();
    (has_any, has_any && query.iter(world).any(is_in_world))
}

/// Lets the user interfaces react to one frame of input. `camera` is that of the game, for
/// canvases in the world, and `screen` the size of the picture in pixels.
///
/// Does nothing unless [`UiState::start`] was called.
pub fn update(
    scene: &mut Scene,
    input: &UiInput,
    camera: Option<ViewPoint>,
    screen: Vec2,
) -> Vec<UiMessage> {
    let Some(mut state) = scene.world_mut().remove_resource::<UiState>() else {
        return Vec::new();
    };
    let canvases = if find_canvases(scene.world_mut()).0 {
        place_canvases(scene, input.pointer, camera, screen)
    } else {
        Vec::new()
    };
    let mut update = Update {
        scene,
        input,
        canvases,
        state: &mut state,
    };
    update.start();
    update.forget_missing();
    update.pointer();
    update.navigation();
    update.colors();
    let messages = std::mem::take(&mut state.messages);
    scene.world_mut().insert_resource(state);
    messages
}

struct Update<'a> {
    scene: &'a mut Scene,
    input: &'a UiInput,
    canvases: Vec<PlacedCanvas>,
    state: &'a mut UiState,
}

impl Update<'_> {
    fn event_system(&mut self) -> Option<EventSystem> {
        let world = self.scene.world_mut();
        let mut query = world.query::<&EventSystem>();
        query.iter(world).next().cloned()
    }

    fn start(&mut self) {
        if std::mem::replace(&mut self.state.was_started, true) {
            return;
        }
        let first = self.event_system().and_then(|e| e.first_selected.get());
        self.state.select(first);
    }

    /// Objects may have been destroyed or deactivated.
    fn forget_missing(&mut self) {
        let scene = &*self.scene;
        let is_there = |id: &ObjectId| scene.is_active_in_hierarchy(*id);
        if self.state.selected.is_some_and(|id| !is_there(&id)) {
            self.state.selected = None;
        }
        self.state.hovered.retain(is_there);
        for press in self.state.presses.iter_mut().flatten() {
            press.hit = press.hit.filter(is_there);
            press.control = press.control.filter(is_there);
        }
    }

    // Pointer

    fn pointer(&mut self) {
        let world = self.scene.world();
        let hit = self.canvases.iter().find_map(|canvas| canvas.hit(world));
        let hit = hit.and_then(|entity| self.scene.id_of(entity));
        let pointer = self.input.pointer.unwrap_or(self.state.pointer);
        let delta = pointer - std::mem::replace(&mut self.state.pointer, pointer);
        self.hover(hit);
        for button in 0..self.input.buttons.len() {
            let PointerButton { pressed, released } = self.input.buttons[button];
            // Both can happen in one frame, in either order.
            if released && self.state.presses[button].is_some() {
                self.release(button, hit);
                if pressed {
                    self.press(button, hit);
                }
                continue;
            }
            if pressed {
                self.press(button, hit);
            }
            if released {
                self.release(button, hit);
            }
            self.drag(button, delta);
        }
        if self.input.scroll != Vec2::ZERO
            && let Some(hit) = hit
        {
            let scroll = self.input.scroll.to_array();
            let fill = |message: &mut UiMessage| message.scroll = scroll;
            self.state.send(UiMessageKind::Scroll, hit, fill);
        }
    }

    fn hover(&mut self, hit: Option<ObjectId>) {
        let chain: Vec<_> = hit
            .into_iter()
            .flat_map(|hit| with_parents(self.scene, hit))
            .collect();
        let old = std::mem::replace(&mut self.state.hovered, chain.clone());
        for id in old.iter().filter(|id| !chain.contains(id)) {
            self.state.send(UiMessageKind::PointerExit, *id, |_| {});
        }
        for id in chain.iter().filter(|id| !old.contains(id)) {
            self.state.send(UiMessageKind::PointerEnter, *id, |_| {});
        }
    }

    fn press(&mut self, button: usize, hit: Option<ObjectId>) {
        let control = hit.and_then(|hit| control_above(self.scene, hit));
        let position = self.state.pointer;
        let time = self.input.time;
        let is_repeated = |last: &Press| {
            last.hit == hit
                && time - last.time < DOUBLE_CLICK_TIME
                && last.position.distance(position) < DRAG_THRESHOLD
        };
        let clicks = match self.state.last_press.filter(is_repeated) {
            Some(last) => last.clicks + 1,
            None => 1,
        };
        let press = Press {
            hit,
            control,
            position,
            is_dragging: false,
            offset: 0.0,
            time,
            clicks,
        };
        self.state.presses[button] = Some(press);
        self.state.last_press = Some(press);
        if let Some(hit) = hit {
            let fill = pointer_message(button, &press);
            self.state.send(UiMessageKind::PointerDown, hit, fill);
        }
        if button != 0 {
            return;
        }
        let control = control.filter(|control| is_usable(self.scene, *control));
        self.state.select(control);
        if let Some(control) = control
            && let Some((pointed, is_on_handle)) = self.pointed_value(control)
        {
            if is_on_handle {
                let slider = self.scene.component::<Slider>(control);
                let current = slider.map_or(0.0, Slider::normalized_value);
                if let Some(press) = &mut self.state.presses[button] {
                    press.offset = current - pointed;
                }
            } else {
                self.set_slider(control, pointed);
            }
        }
    }

    fn drag(&mut self, button: usize, delta: Vec2) {
        let Some(mut press) = self.state.presses[button] else {
            return;
        };
        if delta == Vec2::ZERO {
            return;
        }
        if button == 0
            && let Some(control) = press.control
            && is_usable(self.scene, control)
            && let Some((pointed, _)) = self.pointed_value(control)
        {
            self.set_slider(control, pointed + press.offset);
        }
        let fill = pointer_message(button, &press);
        if !press.is_dragging && self.state.pointer.distance(press.position) >= DRAG_THRESHOLD {
            press.is_dragging = true;
            self.state.presses[button] = Some(press);
            if let Some(hit) = press.hit {
                self.state.send(UiMessageKind::BeginDrag, hit, fill);
            }
        }
        if press.is_dragging
            && let Some(hit) = press.hit
        {
            self.state.send(UiMessageKind::Drag, hit, |message| {
                pointer_message(button, &press)(message);
                message.delta = delta.to_array();
            });
        }
    }

    fn release(&mut self, button: usize, hit: Option<ObjectId>) {
        let Some(press) = self.state.presses[button].take() else {
            return;
        };
        let other = |id: Option<ObjectId>| id.map_or(0, ObjectId::raw);
        if let Some(pressed) = press.hit {
            self.state
                .send(UiMessageKind::PointerUp, pressed, |message| {
                    pointer_message(button, &press)(message);
                    message.other = other(hit);
                });
        }
        let control = hit.and_then(|hit| control_above(self.scene, hit));
        if button == 0
            && let Some(control) = control
            && press.control == Some(control)
        {
            self.click(control);
        }
        if press.is_dragging {
            if let Some(hit) = hit {
                self.state.send(UiMessageKind::Drop, hit, |message| {
                    pointer_message(button, &press)(message);
                    message.other = other(press.hit);
                });
            }
            if let Some(pressed) = press.hit {
                let fill = pointer_message(button, &press);
                self.state.send(UiMessageKind::EndDrag, pressed, fill);
            }
        }
    }

    // Controls

    /// What a click or the submit key does.
    fn click(&mut self, control: ObjectId) {
        if !is_usable(self.scene, control) {
            return;
        }
        if self.scene.component::<Button>(control).is_some() {
            self.state.send(UiMessageKind::Clicked, control, |_| {});
        }
        let switched = self.scene.edit_component(control, |toggle: &mut Toggle| {
            toggle.is_on = !toggle.is_on;
            toggle.is_on
        });
        if let Some(is_on) = switched {
            let fill = |message: &mut UiMessage| message.value = f32::from(u8::from(is_on));
            self.state.send(UiMessageKind::ValueChanged, control, fill);
        }
    }

    /// `normalized` is from 0 to 1.
    fn set_slider(&mut self, id: ObjectId, normalized: f32) {
        let Some(slider) = self.scene.component::<Slider>(id) else {
            return;
        };
        let value = slider.value_at(normalized);
        if value == slider.value {
            return;
        }
        self.scene
            .edit_component(id, |slider: &mut Slider| slider.value = value);
        let fill = |message: &mut UiMessage| message.value = value;
        self.state.send(UiMessageKind::ValueChanged, id, fill);
    }

    /// The value of a slider from 0 to 1 where the pointer is, and whether the pointer is on
    /// the handle.
    fn pointed_value(&self, id: ObjectId) -> Option<(f32, bool)> {
        let slider = self.scene.component::<Slider>(id)?;
        let world = self.scene.world();
        let find = |reference: crate::ObjectReference| self.scene.entity(reference.get()?);
        let handle = find(slider.handle_rect);
        let moved = handle.or_else(|| find(slider.fill_rect))?;
        let area = world.get::<ChildOf>(moved)?.parent();
        let (canvas, area) = self.canvases.iter().find_map(|canvas| {
            let element = canvas.layout.get(area)?;
            Some((canvas, element))
        })?;
        let size = area.size();
        let place = (canvas.local_pointer(area)? - area.min) / size.max(Vec2::splat(1e-3));
        let mut value = if slider.direction.is_vertical() {
            place.y
        } else {
            place.x
        };
        if slider.direction.is_reversed() {
            value = 1.0 - value;
        }
        let is_on_handle = handle
            .and_then(|handle| canvas.layout.get(handle))
            .and_then(|handle| Some((handle, canvas.local_pointer(handle)?)))
            .is_some_and(|(handle, point)| {
                point.cmpge(handle.min).all() && point.cmple(handle.max).all()
            });
        Some((value, is_on_handle))
    }

    // Keyboard and gamepads

    fn navigation(&mut self) {
        let is_wanted = self
            .event_system()
            .is_none_or(|events| events.send_navigation_events);
        if !is_wanted {
            return;
        }
        let direction = main_direction(self.input.direction);
        let is_new = direction != std::mem::replace(&mut self.state.direction, direction);
        let is_due = direction != Vec2::ZERO && (is_new || self.input.time >= self.state.next_move);
        if is_due {
            let wait = if is_new {
                NAVIGATION_DELAY
            } else {
                NAVIGATION_INTERVAL
            };
            self.state.next_move = self.input.time + wait;
        }
        let Some(selected) = self.state.selected else {
            return;
        };
        if is_due {
            self.move_selection(selected, direction);
        }
        if self.input.submit {
            self.state.send(UiMessageKind::Submit, selected, |_| {});
            self.click(selected);
        }
        if self.input.cancel {
            self.state.send(UiMessageKind::Cancel, selected, |_| {});
        }
    }

    fn move_selection(&mut self, selected: ObjectId, direction: Vec2) {
        if let Some(slider) = self.scene.component::<Slider>(selected)
            && slider.interactable
        {
            let along = if slider.direction.is_vertical() {
                direction.y
            } else {
                direction.x
            };
            if along != 0.0 {
                let sign = if slider.direction.is_reversed() {
                    -along
                } else {
                    along
                };
                let range = (slider.max_value - slider.min_value).abs().max(1e-6);
                let step = if slider.whole_numbers {
                    (range * SLIDER_STEP).round().max(1.0) / range
                } else {
                    SLIDER_STEP
                };
                let value = slider.normalized_value() + step * sign;
                self.set_slider(selected, value);
                return;
            }
        }
        if let Some(next) = self.next_control(selected, direction) {
            self.state.select(Some(next));
        }
    }

    /// The control that is closest in a direction, on the same canvas.
    fn next_control(&self, selected: ObjectId, direction: Vec2) -> Option<ObjectId> {
        let world = self.scene.world();
        let entity = self.scene.entity(selected)?;
        let mode = selectable(world, entity).map_or(NavigationMode::Automatic, |s| s.navigation);
        let is_allowed = match mode {
            NavigationMode::Automatic => true,
            NavigationMode::None => false,
            NavigationMode::Horizontal => direction.x != 0.0,
            NavigationMode::Vertical => direction.y != 0.0,
        };
        if !is_allowed {
            return None;
        }
        let (canvas, from) = self.canvases.iter().find_map(|canvas| {
            let element = canvas.layout.get(entity)?;
            Some((canvas, *element))
        })?;
        // From the middle of the edge in that direction.
        let middle = (from.min + from.max) / 2.0;
        let edge = middle + direction * from.size() / 2.0;
        let start = from.matrix.transform_point3(edge.extend(0.0));
        let towards = from.matrix.transform_vector3(direction.extend(0.0));
        let towards = towards.normalize_or_zero();
        let mut best: Option<(f32, Entity)> = None;
        for element in &canvas.layout.elements {
            if element.entity == entity {
                continue;
            }
            let Some(other) = selectable(world, element.entity) else {
                continue;
            };
            if !other.interactable || other.navigation == NavigationMode::None {
                continue;
            }
            let center = (element.min + element.max) / 2.0;
            let way = element.matrix.transform_point3(center.extend(0.0)) - start;
            let along = way.dot(towards);
            if along <= 1e-3 {
                continue;
            }
            // Close ones and those straight ahead are better.
            let score = along / way.length_squared();
            if best.is_none_or(|(other, _)| score > other) {
                best = Some((score, element.entity));
            }
        }
        self.scene.id_of(best?.1)
    }

    // Colors

    fn colors(&mut self) {
        let world = self.scene.world();
        let mut fades = HashMap::new();
        let pressed = self.state.presses[0].and_then(|press| press.control);
        let hovered = self.state.hovered.first();
        let hovered = hovered.and_then(|id| control_above(self.scene, *id));
        for element in self.canvases.iter().flat_map(|c| &c.layout.elements) {
            let Some(selectable) = selectable(world, element.entity) else {
                continue;
            };
            let id = self.scene.id_of(element.entity);
            let target = if !selectable.interactable {
                selectable.disabled_color
            } else if id.is_some() && id == pressed && id == hovered {
                selectable.pressed_color
            } else if id.is_some() && id == self.state.selected {
                selectable.selected_color
            } else if id.is_some() && id == hovered {
                selectable.highlighted_color
            } else {
                selectable.normal_color
            };
            let graphic = graphic(self.scene, element.entity, &selectable);
            let mut fade = match self.state.fades.get(&graphic) {
                Some(fade) => *fade,
                None => Fade {
                    color: target,
                    target,
                    remaining: 0.0,
                },
            };
            if fade.target != target {
                fade.target = target;
                fade.remaining = selectable.fade_duration;
            }
            if fade.remaining > self.input.delta {
                let part = self.input.delta / fade.remaining;
                fade.color = fade.color.lerp(target, part);
                fade.remaining -= self.input.delta;
            } else {
                fade.color = target;
                fade.remaining = 0.0;
            }
            fades.insert(graphic, fade);
        }
        self.state.fades = fades;
    }
}

fn pointer_message(button: usize, press: &Press) -> impl FnOnce(&mut UiMessage) + use<> {
    let press = *press;
    move |message| {
        message.button = button as i32;
        message.press_position = press.position.to_array();
        message.click_count = press.clicks;
    }
}

/// Only up, down, left or right.
fn main_direction(direction: Vec2) -> Vec2 {
    if direction.length() < NAVIGATION_THRESHOLD {
        Vec2::ZERO
    } else if direction.x.abs() > direction.y.abs() {
        vec2(direction.x.signum(), 0.0)
    } else {
        vec2(0.0, direction.y.signum())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use UiMessageKind::{
        BeginDrag, Clicked, Deselect, Drag, Drop, EndDrag, PointerDown, PointerEnter, PointerExit,
        PointerUp, Select, Submit, ValueChanged,
    };
    use glam::vec3;

    use super::*;
    use crate::{
        ComponentRegistry, ObjectReference,
        components::Transform,
        render::game_camera,
        templates::{ObjectTemplate, UiTemplate},
        ui::RectTransform,
    };

    const SCREEN: Vec2 = vec2(800.0, 600.0);

    struct Test {
        scene: Scene,
        input: UiInput,
    }

    impl Test {
        fn new() -> Self {
            let registry = Arc::new(ComponentRegistry::with_engine_components());
            let mut scene = Scene::new(registry);
            ObjectTemplate::Camera.create(&mut scene, None);
            UiState::start(scene.world_mut());
            Self {
                scene,
                input: UiInput {
                    delta: 0.02,
                    ..Default::default()
                },
            }
        }

        /// `x` and `y` are relative to the center of the screen.
        fn add(&mut self, template: UiTemplate, x: f32, y: f32) -> ObjectId {
            let id = ObjectTemplate::Ui(template).create(&mut self.scene, None);
            self.scene.edit_component(id, |rect: &mut RectTransform| {
                rect.anchored_position = vec2(x, y);
            });
            id
        }

        fn frame(&mut self) -> Vec<(UiMessageKind, ObjectId)> {
            self.input.time += f64::from(self.input.delta);
            let camera = game_camera(&self.scene, SCREEN).map(|(_, from)| from);
            let messages = update(&mut self.scene, &self.input, camera, SCREEN);
            // The input was only for this frame.
            self.input.buttons = Default::default();
            self.input.submit = false;
            messages
                .iter()
                .map(|message| (message.kind, ObjectId::from_raw(message.target)))
                .collect()
        }

        fn point(&mut self, x: f32, y: f32) -> Vec<(UiMessageKind, ObjectId)> {
            self.input.pointer = Some(SCREEN / 2.0 + vec2(x, y));
            self.frame()
        }

        fn press(&mut self) -> Vec<(UiMessageKind, ObjectId)> {
            self.input.buttons[0].pressed = true;
            self.frame()
        }

        fn release(&mut self) -> Vec<(UiMessageKind, ObjectId)> {
            self.input.buttons[0].released = true;
            self.frame()
        }

        fn child(&self, id: ObjectId) -> ObjectId {
            self.scene.siblings(Some(id))[0]
        }

        fn color(&self, id: ObjectId) -> Color {
            let entity = self.scene.entity(id).unwrap();
            tint(&self.scene, entity).unwrap().1
        }
    }

    #[test]
    fn buttons_are_clicked() {
        let mut test = Test::new();
        let button = test.add(UiTemplate::Button, 0.0, 100.0);
        // The text is in front of the button, but does not get the click.
        let text = test.child(button);
        let canvas = test.scene.parent(button).unwrap();
        assert!(test.point(0.0, 0.0).is_empty());
        assert_eq!(
            test.point(10.0, 100.0),
            [text, button, canvas].map(|id| (PointerEnter, id))
        );
        assert_eq!(test.press(), [(PointerDown, text), (Select, button)]);
        assert_eq!(test.release(), [(PointerUp, text), (Clicked, button)]);

        // Released somewhere else.
        test.press();
        let messages = test.point(300.0, 0.0);
        assert!(messages.contains(&(PointerExit, button)) && messages.contains(&(BeginDrag, text)));
        let messages = test.release();
        assert_eq!(messages, [(PointerUp, text), (EndDrag, text)]);

        // Pressing nothing removes the selection.
        assert_eq!(test.press(), [(Deselect, button)]);
        test.release();
        test.scene
            .edit_component(button, |button: &mut Button| button.interactable = false);
        test.point(10.0, 100.0);
        test.press();
        assert_eq!(test.release(), [(PointerUp, text)]);
    }

    #[test]
    fn short_clicks_count() {
        let mut test = Test::new();
        let button = test.add(UiTemplate::Button, 0.0, 0.0);
        test.point(0.0, 0.0);
        test.input.buttons[0] = PointerButton {
            pressed: true,
            released: true,
        };
        assert!(test.frame().contains(&(Clicked, button)));
        assert!(test.state().presses[0].is_none());
    }

    impl Test {
        fn state(&self) -> &UiState {
            self.scene.world().resource::<UiState>()
        }
    }

    #[test]
    fn elements_in_front_hide_others() {
        let mut test = Test::new();
        let button = test.add(UiTemplate::Button, 0.0, 0.0);
        let image = test.add(UiTemplate::Image, 0.0, 0.0);
        test.point(0.0, 0.0);
        assert_eq!(test.press(), [(PointerDown, image)]);
        test.release();
        test.scene
            .edit_component(image, |image: &mut Image| image.raycast_target = false);
        test.press();
        assert!(test.release().contains(&(Clicked, button)));
    }

    #[test]
    fn sliders_follow_the_pointer() {
        let mut test = Test::new();
        let slider = test.add(UiTemplate::Slider, 0.0, 0.0);
        let value = |test: &Test| test.scene.component::<Slider>(slider).unwrap().value;
        // The area of the handle is 140 units wide.
        test.point(35.0, 0.0);
        assert!(test.press().contains(&(ValueChanged, slider)));
        assert!((value(&test) - 0.75).abs() < 1e-4);
        // The handle stays where it was taken.
        test.release();
        test.point(40.0, 0.0);
        assert!(!test.press().contains(&(ValueChanged, slider)));
        test.point(5.0, 0.0);
        assert!((value(&test) - 0.5).abs() < 1e-4, "{}", value(&test));
        test.point(-500.0, 200.0);
        assert_eq!(value(&test), 0.0);
        test.release();

        test.scene.edit_component(slider, |slider: &mut Slider| {
            slider.max_value = 10.0;
            slider.whole_numbers = true;
        });
        test.input.direction = vec2(1.0, 0.0);
        test.frame();
        assert_eq!(value(&test), 1.0);
        // It moves again only after a while.
        test.frame();
        assert_eq!(value(&test), 1.0);
        for _ in 0..33 {
            test.frame();
        }
        assert_eq!(value(&test), 3.0);
    }

    #[test]
    fn toggles_switch() {
        let mut test = Test::new();
        let toggle = test.add(UiTemplate::Toggle, 0.0, 0.0);
        test.point(20.0, 0.0);
        test.press();
        assert!(test.release().contains(&(ValueChanged, toggle)));
        assert!(!test.scene.component::<Toggle>(toggle).unwrap().is_on);
    }

    #[test]
    fn directions_move_the_selection() {
        let mut test = Test::new();
        let places = [(0.0, 100.0), (0.0, 0.0), (200.0, 0.0), (0.0, -100.0)];
        let [top, middle, right, bottom] = places.map(|(x, y)| test.add(UiTemplate::Button, x, y));
        let events = test
            .scene
            .siblings(None)
            .into_iter()
            .find(|id| test.scene.component::<EventSystem>(*id).is_some());
        test.scene
            .edit_component(events.unwrap(), |events: &mut EventSystem| {
                events.first_selected = ObjectReference::new(Some(top));
            });
        let mut go = |x, y| {
            test.input.direction = Vec2::ZERO;
            test.frame();
            test.input.direction = vec2(x, y);
            test.frame();
            test.state().selected().unwrap()
        };
        assert_eq!(go(0.0, -1.0), middle);
        assert_eq!(go(0.9, 0.1), right);
        assert_eq!(go(-1.0, 0.0), middle);
        assert_eq!(go(0.0, -1.0), bottom);
        assert_eq!(go(0.0, -1.0), bottom);
        test.input.submit = true;
        assert_eq!(test.frame(), [(Submit, bottom), (Clicked, bottom)]);
    }

    #[test]
    fn colors_change_slowly() {
        let mut test = Test::new();
        let button = test.add(UiTemplate::Button, 0.0, 0.0);
        test.frame();
        assert_eq!(test.color(button), Color::WHITE);
        test.point(0.0, 0.0);
        let color = test.color(button);
        let highlighted = Selectable::default().highlighted_color;
        assert!(color.r < 1.0 && color.r > highlighted.r);
        (0..6).for_each(|_| drop(test.frame()));
        assert_eq!(test.color(button), highlighted);
        // Nothing stays when the game ends.
        UiState::stop(test.scene.world_mut());
        assert_eq!(test.color(button), Color::WHITE);
    }

    #[test]
    fn canvases_in_the_world_can_be_used() {
        let mut test = Test::new();
        let button = test.add(UiTemplate::Button, 0.0, 0.0);
        let canvas = test.scene.parent(button).unwrap();
        test.scene.edit_component(canvas, |canvas: &mut Canvas| {
            canvas.render_mode = RenderMode::WorldSpace;
        });
        test.scene
            .edit_component(canvas, |transform: &mut Transform| {
                transform.position = vec3(0.0, 0.0, 5.0);
                transform.rotation = vec3(0.0, 40.0, 0.0);
                transform.scale = Vec3::splat(0.01);
            });
        test.point(0.0, 0.0);
        test.press();
        assert!(test.release().contains(&(Clicked, button)));
        assert!(test.point(0.0, 200.0).contains(&(PointerExit, button)));
    }

    #[test]
    fn something_can_be_dragged_to_something_else() {
        let mut test = Test::new();
        let item = test.add(UiTemplate::Image, 0.0, 0.0);
        let slot = test.add(UiTemplate::Image, 300.0, 0.0);
        test.point(0.0, 0.0);
        test.press();
        // Too short.
        assert!(test.point(5.0, 0.0).is_empty());
        let messages = test.point(300.0, 0.0);
        assert!(messages.ends_with(&[(BeginDrag, item), (Drag, item)]));
        assert_eq!(
            test.release(),
            [(PointerUp, item), (Drop, slot), (EndDrag, item)]
        );
    }
}
