//! Moving the contents of scroll views.

use bevy_ecs::entity::Entity;
use glam::{Vec2, Vec3, vec2};

use super::{PlacedCanvas, Update, with_parents};
use crate::{
    ObjectId, ObjectReference, Scene,
    ui::{Element, MovementType, RectTransform, ScrollRect, Scrollbar},
};

/// Units per second for every unit of the sensitivity, with a stick.
const STICK_SPEED: f32 = 20.0;
/// Slower contents stop.
const MIN_SPEED: f32 = 1.0;

/// A scroll view on the move.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Scroll {
    /// In units per second.
    velocity: Vec2,
    /// Where the content and the pointer were when the player began to drag.
    grab: Option<(Vec2, Vec2)>,
    /// The values that the scrollbars had last. Others come from the player or a script.
    values: [Option<f32>; 2],
}

/// The content of a scroll view and the part that is visible, in units of the viewport.
struct View {
    content: ObjectId,
    /// The bottom left and top right corner.
    shown: [Vec2; 2],
    all: [Vec2; 2],
    /// Where the pointer is.
    pointer: Option<Vec2>,
}

impl View {
    fn size(&self) -> Vec2 {
        self.shown[1] - self.shown[0]
    }

    /// How much larger the content is.
    fn hidden(&self) -> Vec2 {
        (self.all[1] - self.all[0] - self.size()).max(Vec2::ZERO)
    }

    /// How far the content has to move back after it was moved by `offset`.
    fn correction(&self, offset: Vec2) -> Vec2 {
        let ([shown_min, shown_max], [min, max]) = (self.shown, self.all);
        let (min, max) = (min + offset, max + offset);
        let hidden = self.hidden();
        let x = if hidden.x <= 0.0 || min.x > shown_min.x {
            shown_min.x - min.x
        } else {
            (shown_max.x - max.x).max(0.0)
        };
        let y = if hidden.y <= 0.0 || max.y < shown_max.y {
            shown_max.y - max.y
        } else {
            (shown_min.y - min.y).min(0.0)
        };
        vec2(x, y)
    }

    /// The part of the way that is scrolled, from the left and from the bottom.
    fn place(&self) -> Vec2 {
        let hidden = self.hidden();
        let way = (self.shown[0] - self.all[0]) / hidden.max(Vec2::splat(1e-3));
        // Without anything to scroll, everything is at the top left.
        Vec2::select(hidden.cmpgt(Vec2::splat(1e-3)), way, vec2(0.0, 1.0))
            .clamp(Vec2::ZERO, Vec2::ONE)
    }
}

/// The corners of an element in units of another one.
pub(super) fn bounds_in(element: &Element, other: &Element) -> [Vec2; 2] {
    let matrix = other.matrix.inverse();
    let corners = element.corners();
    let corners = corners.map(|corner| matrix.transform_point3(corner).truncate());
    let min = corners.into_iter().reduce(Vec2::min).unwrap_or_default();
    let max = corners.into_iter().reduce(Vec2::max).unwrap_or_default();
    [min, max]
}

impl PlacedCanvas {
    /// Whether the middle of an element is not hidden by a mask.
    pub(super) fn is_middle_visible(&self, element: &Element) -> bool {
        let middle = (element.min + element.max) / 2.0;
        let point = element.matrix.transform_point3(middle.extend(0.0));
        let planes = &self.layout.clips[element.clip].planes;
        planes
            .iter()
            .all(|plane| plane.dot(point.extend(1.0)) >= 0.0)
    }
}

/// The closest scroll view above an element that can move in one of the directions.
pub(super) fn scroll_rect_above(scene: &Scene, id: ObjectId, along: [bool; 2]) -> Option<ObjectId> {
    with_parents(scene, id).find(|id| {
        let scroll = scene.component::<ScrollRect>(*id);
        scroll.is_some_and(|s| (s.horizontal && along[0]) || (s.vertical && along[1]))
    })
}

impl Update<'_> {
    fn view(&self, id: ObjectId, scroll: &ScrollRect) -> Option<View> {
        let find = |reference: ObjectReference| self.scene.entity(reference.get()?);
        let content = find(scroll.content)?;
        let viewport = find(scroll.viewport).or_else(|| self.scene.entity(id))?;
        self.canvases.iter().find_map(|canvas| {
            let element = canvas.layout.get(viewport)?;
            Some(View {
                content: self.scene.id_of(content)?,
                shown: [element.min, element.max],
                all: bounds_in(canvas.layout.get(content)?, element),
                pointer: canvas.local_pointer(element),
            })
        })
    }

    /// Begins to drag the contents above an element. Returns whether there are any.
    pub(super) fn grab_contents(&mut self, hit: ObjectId, way: Vec2) -> bool {
        let is_horizontal = way.x.abs() > way.y.abs();
        let along = [is_horizontal, !is_horizontal];
        let id = scroll_rect_above(self.scene, hit, along)
            .or_else(|| scroll_rect_above(self.scene, hit, [true; 2]));
        let Some(id) = id else {
            return false;
        };
        let Some(scroll) = self.scene.component::<ScrollRect>(id) else {
            return false;
        };
        let Some(view) = self.view(id, scroll) else {
            return false;
        };
        let content = self.scene.component::<RectTransform>(view.content);
        let (Some(rect), Some(pointer)) = (content, view.pointer) else {
            return false;
        };
        let grab = Some((rect.anchored_position, pointer));
        self.state.scrolls.entry(id).or_default().grab = grab;
        true
    }

    pub(super) fn release_contents(&mut self) {
        for scroll in self.state.scrolls.values_mut() {
            scroll.grab = None;
        }
    }

    /// The wheel, or the right stick of a gamepad. Contains the scroll view and how far it
    /// moves.
    fn wheel(&self) -> Option<(ObjectId, Vec2)> {
        let wheel = self.input.scroll;
        if wheel != Vec2::ZERO {
            let hit = *self.state.hovered.first()?;
            let along = [wheel.x != 0.0, wheel.y != 0.0];
            let id = scroll_rect_above(self.scene, hit, along)
                .or_else(|| scroll_rect_above(self.scene, hit, [true; 2]))?;
            let scroll = self.scene.component::<ScrollRect>(id)?;
            let way = if scroll.horizontal && !scroll.vertical && wheel.x == 0.0 {
                // The wheel also moves contents that are only wide.
                vec2(wheel.y, 0.0)
            } else {
                vec2(wheel.x, -wheel.y)
            };
            return Some((id, way * scroll.scroll_sensitivity));
        }
        let stick = self.input.scroll_stick;
        if stick == Vec2::ZERO {
            return None;
        }
        let along = [stick.x != 0.0, stick.y != 0.0];
        let selected = self.state.selected;
        let above = selected.and_then(|id| scroll_rect_above(self.scene, id, along));
        let id = above.or_else(|| {
            let mut elements = self.canvases.iter().flat_map(|c| &c.layout.elements);
            elements.find_map(|element| {
                let id = self.scene.id_of(element.entity)?;
                self.scene.component::<ScrollRect>(id).map(|_| id)
            })
        })?;
        let scroll = self.scene.component::<ScrollRect>(id)?;
        let speed = scroll.scroll_sensitivity * STICK_SPEED * self.input.delta;
        Some((id, vec2(-stick.x, -stick.y) * speed))
    }

    /// How far contents have to move so that an element is seen.
    fn reveal(&self) -> Option<(ObjectId, Vec2)> {
        let selected = self.state.reveal?;
        let id = scroll_rect_above(self.scene, selected, [true; 2])?;
        let view = self.view(id, self.scene.component::<ScrollRect>(id)?)?;
        let find = |id: ObjectId| -> Option<(&PlacedCanvas, &Element)> {
            let entity: Entity = self.scene.entity(id)?;
            let mut canvases = self.canvases.iter();
            canvases.find_map(|canvas| Some((canvas, canvas.layout.get(entity)?)))
        };
        let (_, content) = find(view.content)?;
        let (_, element) = find(selected)?;
        // In units of the content, which are those of the viewport.
        let [min, max] = bounds_in(element, content);
        let start = view.all[0] - content.min;
        let (min, max) = (min + start, max + start);
        let [shown_min, shown_max] = view.shown;
        let way = |min: f32, max: f32, low: f32, high: f32| {
            if min < low {
                low - min
            } else if max > high {
                high - max
            } else {
                0.0
            }
        };
        Some((
            id,
            vec2(
                way(min.x, max.x, shown_min.x, shown_max.x),
                way(min.y, max.y, shown_min.y, shown_max.y),
            ),
        ))
    }

    /// Moves the contents of all scroll views.
    pub(super) fn scrolling(&mut self) {
        let wheel = self.wheel();
        let reveal = self.reveal();
        self.state.reveal = None;
        let elements = self.canvases.iter().flat_map(|c| &c.layout.elements);
        let world = self.scene.world();
        let found: Vec<(ObjectId, ScrollRect)> = elements
            .filter_map(|element| {
                let scroll = world.get::<ScrollRect>(element.entity)?;
                Some((self.scene.id_of(element.entity)?, scroll.clone()))
            })
            .collect();
        self.state
            .scrolls
            .retain(|id, _| found.iter().any(|(other, _)| other == id));
        for (id, scroll) in found {
            let push = [wheel, reveal].into_iter().flatten();
            let push = push.filter(|(other, _)| *other == id).map(|(_, way)| way);
            let push = push.reduce(|a, b| a + b);
            self.scroll(id, &scroll, push);
        }
    }

    fn scroll(&mut self, id: ObjectId, scroll: &ScrollRect, push: Option<Vec2>) {
        let Some(view) = self.view(id, scroll) else {
            return;
        };
        let Some(rect) = self.scene.component::<RectTransform>(view.content) else {
            return;
        };
        let position = rect.anchored_position;
        let mut state = self.state.scrolls.get(&id).copied().unwrap_or_default();
        let delta = self.input.delta.max(1e-4);
        let axes = vec2(
            f32::from(u8::from(scroll.horizontal)),
            f32::from(u8::from(scroll.vertical)),
        );
        let correct = |offset: Vec2| match scroll.movement_type {
            MovementType::Unrestricted => Vec2::ZERO,
            _ => view.correction(offset) * axes,
        };

        let mut offset = Vec2::ZERO;
        if let Some((start, grabbed)) = state.grab {
            if let Some(pointer) = view.pointer {
                offset = (start + pointer - grabbed - position) * axes;
                let correction = correct(offset);
                offset += correction;
                if scroll.movement_type == MovementType::Elastic {
                    // The further it is pulled, the harder it gets.
                    let size = view.size().max(Vec2::ONE);
                    let pull = correction.abs();
                    offset -= correction.signum() * pull * size / (pull * 0.55 + size) * 0.55;
                }
            }
            let speed = Vec3::from((offset / delta, 0.0)).truncate();
            state.velocity = state.velocity.lerp(speed, (delta * 10.0).min(1.0));
        } else if let Some(push) = push {
            offset = push * axes;
            offset += correct(offset);
            state.velocity = Vec2::ZERO;
        } else {
            if !scroll.inertia {
                state.velocity = Vec2::ZERO;
            }
            offset = state.velocity * delta;
            state.velocity *= scroll.deceleration_rate.clamp(0.0, 1.0).powf(delta);
            let correction = correct(offset);
            let is_out = correction.abs().cmpgt(Vec2::splat(0.01));
            // A script has moved it far away.
            let is_far = correction.abs().cmpgt(view.size()).any();
            let share = match scroll.movement_type {
                _ if is_far => Vec2::ONE,
                MovementType::Elastic => {
                    let share = 1.0 - (-4.0 * delta / scroll.elasticity.max(1e-3)).exp();
                    Vec2::select(
                        correction.abs().cmplt(Vec2::splat(0.1)),
                        Vec2::ONE,
                        Vec2::splat(share),
                    )
                }
                _ => Vec2::ONE,
            };
            offset += correction * share;
            state.velocity = Vec2::select(is_out, Vec2::ZERO, state.velocity);
            let is_slow = state.velocity.abs().cmplt(Vec2::splat(MIN_SPEED));
            state.velocity = Vec2::select(is_slow, Vec2::ZERO, state.velocity);
        }

        // Scrollbars that were moved decide where the content is.
        let hidden = view.hidden();
        let bars = [scroll.horizontal_scrollbar, scroll.vertical_scrollbar];
        for (axis, bar) in bars.into_iter().enumerate() {
            let value = bar
                .get()
                .and_then(|id| self.scene.component::<Scrollbar>(id));
            let value = value.map(|bar| bar.value);
            if let (Some(value), Some(last)) = (value, state.values[axis])
                && value != last
                && hidden[axis] > 0.0
            {
                let wanted = view.shown[0][axis] - value * hidden[axis];
                offset[axis] = wanted - view.all[0][axis];
                state.velocity[axis] = 0.0;
            }
        }
        if offset.abs().max_element() > 1e-3 {
            self.scene
                .edit_component(view.content, |rect: &mut RectTransform| {
                    rect.anchored_position = position + offset;
                });
        }

        let moved = View {
            all: view.all.map(|corner| corner + offset),
            ..view
        };
        let place = moved.place();
        let sizes = moved.size() / (moved.all[1] - moved.all[0]).max(Vec2::splat(1e-3));
        for (axis, bar) in bars.into_iter().enumerate() {
            let Some(id) = bar.get() else {
                continue;
            };
            let Some(bar) = self.scene.component::<Scrollbar>(id) else {
                continue;
            };
            // Only one that is moved in steps stays where the player has put it.
            let is_stepped = bar.number_of_steps > 1 && state.values[axis] != Some(bar.value);
            let value = if is_stepped { bar.value } else { place[axis] };
            let size = sizes[axis].clamp(0.0, 1.0);
            state.values[axis] = Some(value);
            if (bar.value - value).abs() > 1e-5 || (bar.size - size).abs() > 1e-5 {
                self.scene.edit_component(id, |bar: &mut Scrollbar| {
                    bar.value = value;
                    bar.size = size;
                });
            } else {
                state.values[axis] = Some(bar.value);
            }
        }
        self.state.scrolls.insert(id, state);
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::Test, *};
    use crate::{templates::UiTemplate, ui::events::UiMessageKind::*};

    /// A scroll view of 200 by 200 units whose content is 500 units high.
    fn view(test: &mut Test) -> (ObjectId, ObjectId) {
        let id = test.add(UiTemplate::ScrollView, 0.0, 0.0);
        let content = test.scene.component::<ScrollRect>(id).unwrap().content;
        let content = content.get().unwrap();
        test.scene
            .edit_component(content, |rect: &mut RectTransform| {
                rect.size_delta.y = 500.0;
            });
        test.frame();
        (id, content)
    }

    fn y(test: &Test, content: ObjectId) -> f32 {
        let rect = test.scene.component::<RectTransform>(content).unwrap();
        rect.anchored_position.y
    }

    fn bar(test: &Test, id: ObjectId) -> ObjectId {
        let scroll = test.scene.component::<ScrollRect>(id).unwrap();
        scroll.vertical_scrollbar.get().unwrap()
    }

    #[test]
    fn the_wheel_scrolls() {
        let mut test = Test::new();
        let (id, content) = view(&mut test);
        let bar = bar(&test, id);
        let value = |test: &Test| {
            let bar = test.scene.component::<Scrollbar>(bar).unwrap();
            (bar.value, bar.size)
        };
        assert_eq!(value(&test).0, 1.0);
        assert!((0.3..0.45).contains(&value(&test).1));
        test.input.pointer = Some(vec2(400.0, 300.0));
        test.frame();
        test.input.scroll = vec2(0.0, -1.0);
        test.frame();
        assert_eq!(y(&test, content), 40.0);
        assert!(value(&test).0 < 1.0);
        // Not beyond the ends.
        test.input.scroll = vec2(0.0, 9.0);
        test.frame();
        assert_eq!(y(&test, content), 0.0);

        // The scrollbar moves the content, too.
        test.input.scroll = Vec2::ZERO;
        test.scene
            .edit_component(bar, |bar: &mut Scrollbar| bar.value = 0.0);
        test.frame();
        assert!((290.0..340.0).contains(&y(&test, content)));
        test.frame();
        assert_eq!(value(&test).0, 0.0);
    }

    #[test]
    fn contents_are_dragged_and_spring_back() {
        let mut test = Test::new();
        let (id, content) = view(&mut test);
        let button = test.add(UiTemplate::Button, 0.0, 0.0);
        test.scene.move_to(button, Some(content), None);
        test.point(0.0, 0.0);
        test.press();
        for step in [5.0, 20.0, 40.0, 60.0] {
            test.point(0.0, step);
        }
        assert!((40.0..60.1).contains(&y(&test, content)));
        // The button was not clicked, and the content goes on moving.
        assert!(!test.release().iter().any(|(kind, _)| *kind == Clicked));
        let before = y(&test, content);
        (0..10).for_each(|_| drop(test.frame()));
        assert!(y(&test, content) > before);

        test.scene
            .edit_component(content, |rect: &mut RectTransform| {
                rect.anchored_position.y = 0.0;
            });
        test.state_mut().scrolls.clear();
        test.point(0.0, 80.0);
        test.press();
        test.point(0.0, 40.0);
        test.point(0.0, 0.0);
        let pulled = y(&test, content);
        assert!((-60.0..-15.0).contains(&pulled), "{pulled}");
        test.release();
        (0..60).for_each(|_| drop(test.frame()));
        assert!(y(&test, content).abs() < 0.01);

        test.scene.edit_component(id, |scroll: &mut ScrollRect| {
            scroll.movement_type = MovementType::Clamped;
        });
        test.point(0.0, 80.0);
        test.press();
        test.point(0.0, 0.0);
        assert!(y(&test, content).abs() < 0.01);
    }

    #[test]
    fn the_selection_stays_visible() {
        let mut test = Test::new();
        let (_, content) = view(&mut test);
        let buttons = [-20.0, -470.0].map(|place| {
            let id = test.add(UiTemplate::Button, 0.0, 0.0);
            test.scene.move_to(id, Some(content), None);
            test.scene.edit_component(id, |rect: &mut RectTransform| {
                rect.anchor_min = vec2(0.5, 1.0);
                rect.anchor_max = vec2(0.5, 1.0);
                rect.anchored_position = vec2(0.0, place);
            });
            id
        });
        test.state_mut().select(Some(buttons[0]));
        test.frame();
        test.input.direction = vec2(0.0, -1.0);
        test.frame();
        assert_eq!(test.state().selected(), Some(buttons[1]));
        assert!(y(&test, content) > 200.0);
        test.input.direction = vec2(0.0, 1.0);
        test.frame();
        assert!(y(&test, content) < 10.0);
        test.input.direction = Vec2::ZERO;
        test.input.scroll_stick = vec2(0.0, -1.0);
        test.frame();
        assert!(y(&test, content) > 10.0);
    }
}
