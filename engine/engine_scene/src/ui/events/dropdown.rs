//! The list of a dropdown.

use glam::{Vec2, vec2};

use super::{Popup, UiMessageKind, Update, scrolling::bounds_in};
use crate::{
    ObjectId,
    ui::{
        Dropdown, GridLayoutGroup, HorizontalLayoutGroup, RectTransform, Text, Toggle,
        VerticalLayoutGroup, canvas_of,
    },
};

/// Above and below the options.
const MARGIN: f32 = 4.0;

/// An open list. It is a copy of the template of its dropdown.
#[derive(Clone, Debug)]
pub(super) struct DropdownList {
    pub root: ObjectId,
    pub owner: ObjectId,
    /// The toggles, one for every option.
    items: Vec<ObjectId>,
}

impl Update<'_> {
    pub(super) fn open_dropdown(&mut self, owner: ObjectId) {
        let Some(dropdown) = self.scene.component::<Dropdown>(owner).cloned() else {
            return;
        };
        let options = dropdown.option_texts();
        let Some(template) = dropdown.template.get().filter(|_| !options.is_empty()) else {
            return;
        };
        let Some(root) = self.scene.duplicate(template) else {
            return;
        };
        let is_toggle = |id: &ObjectId| self.scene.component::<Toggle>(*id).is_some();
        let first = self
            .scene
            .descendants(Some(root))
            .into_iter()
            .find(is_toggle);
        let Some(first) = first else {
            log::warn!("the template of a dropdown has no toggle to repeat");
            self.scene.remove(root);
            return;
        };
        self.scene.set_name(root, "Dropdown List");
        self.scene.set_active(root, true);

        let mut items = vec![first];
        for _ in 1..options.len() {
            // Copies are placed after the last one.
            let last = items.last().copied().unwrap_or(first);
            items.extend(self.scene.duplicate(last));
        }
        let mut chosen = None;
        for (index, (item, option)) in items.iter().zip(&options).enumerate() {
            let is_chosen = usize::try_from(dropdown.value) == Ok(index);
            if is_chosen {
                chosen = Some(*item);
            }
            self.scene
                .edit_component(*item, |toggle: &mut Toggle| toggle.is_on = is_chosen);
            let below = self.scene.descendants(Some(*item)).into_iter();
            let mut below = below.filter(|id| self.scene.component::<Text>(*id).is_some());
            if let Some(label) = below.next() {
                self.scene
                    .edit_component(label, |text: &mut Text| text.text = (*option).to_owned());
            }
            self.scene
                .set_name(*item, &format!("Item {index}: {option}"));
        }
        self.place_list(owner, root, first, options.len());
        self.state.popup = Some(Popup::Dropdown(DropdownList { root, owner, items }));
        let selected = chosen.unwrap_or(first);
        self.state.select(Some(selected));
        self.state.reveal = Some(selected);
    }

    /// Makes the list as high as its options need, but not higher than the template, and moves
    /// it above the dropdown if there is no space below.
    fn place_list(&mut self, owner: ObjectId, root: ObjectId, item: ObjectId, count: usize) {
        let height = |id| {
            let rect = self.scene.component::<RectTransform>(id);
            rect.map_or(0.0, |rect| rect.size_delta.y)
        };
        if let Some(content) = self.scene.parent(item)
            && let Some(entity) = self.scene.entity(content)
        {
            let world = self.scene.world();
            let has_group = world.get::<VerticalLayoutGroup>(entity).is_some()
                || world.get::<GridLayoutGroup>(entity).is_some()
                || world.get::<HorizontalLayoutGroup>(entity).is_some();
            if !has_group {
                log::warn!("the options of a dropdown need a layout group above their toggle");
            }
        }
        let needed = height(item) * count as f32 + 2.0 * MARGIN;
        let list_height = height(root).min(needed);
        let canvas = canvas_of(self.scene, owner).and_then(|id| self.scene.entity(id));
        let entity = self.scene.entity(owner);
        let is_above = canvas.zip(entity).is_some_and(|(canvas, entity)| {
            self.canvases.iter().any(|placed| {
                let elements = (placed.layout.get(canvas), placed.layout.get(entity));
                let (Some(canvas), Some(element)) = elements else {
                    return false;
                };
                let [min, max] = bounds_in(element, canvas);
                let below = min.y - canvas.min.y;
                below < list_height && canvas.max.y - max.y > below
            })
        });
        self.scene.edit_component(root, |rect: &mut RectTransform| {
            rect.size_delta.y = list_height;
            if is_above {
                rect.anchor_min.y = 1.0;
                rect.anchor_max.y = 1.0;
                rect.pivot = vec2(rect.pivot.x, 0.0);
                rect.anchored_position *= Vec2::new(1.0, -1.0);
            }
        });
    }

    /// Closes the list with one of its options.
    pub(super) fn choose_option(&mut self, list: &DropdownList, item: ObjectId) {
        let Some(index) = list.items.iter().position(|other| *other == item) else {
            return;
        };
        self.close_popup();
        let value = i32::try_from(index).unwrap_or(0);
        let changed = self
            .scene
            .edit_component(list.owner, |dropdown: &mut Dropdown| {
                std::mem::replace(&mut dropdown.value, value) != value
            });
        if changed == Some(true) {
            self.state
                .send(UiMessageKind::ValueChanged, list.owner, |message| {
                    message.value = value as f32;
                });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::Test, *};
    use crate::{Scene, templates::UiTemplate, ui::events::UiMessageKind::*};

    fn list(test: &Test) -> Option<DropdownList> {
        match &test.state().popup {
            Some(Popup::Dropdown(list)) => Some(list.clone()),
            _ => None,
        }
    }

    fn value(test: &Test, id: ObjectId) -> i32 {
        test.scene.component::<Dropdown>(id).unwrap().value
    }

    fn middle(test: &Test, id: ObjectId) -> Vec2 {
        let canvas = canvas_of(&test.scene, id).unwrap();
        let find = |scene: &Scene, id| scene.entity(id).unwrap();
        let layout = crate::ui::layout_canvas(
            &test.scene,
            find(&test.scene, canvas),
            glam::Mat4::IDENTITY,
            super::super::tests::SCREEN,
        );
        let corners = layout.get(find(&test.scene, id)).unwrap().corners();
        ((corners[0] + corners[2]) / 2.0).truncate() - super::super::tests::SCREEN / 2.0
    }

    #[test]
    fn options_are_chosen() {
        let mut test = Test::new();
        let id = test.add(UiTemplate::Dropdown, 0.0, 0.0);
        let count = test.scene.descendants(None).len();
        test.point(0.0, 0.0);
        test.press();
        test.release();
        let open = list(&test).unwrap();
        assert_eq!(open.items.len(), 3);
        test.frame();
        // The second one is below the first one, and in front of everything.
        let blocked = test.add(UiTemplate::Image, 0.0, -40.0);
        let place = middle(&test, open.items[1]);
        assert!(place.y < middle(&test, open.items[0]).y && place.y < -15.0);
        test.point(place.x, place.y);
        test.press();
        assert_eq!(value(&test, id), 0);
        assert!(test.release().contains(&(ValueChanged, id)));
        assert_eq!(value(&test, id), 1);
        assert!(list(&test).is_none());
        test.scene.remove(blocked);
        assert_eq!(test.scene.descendants(None).len(), count);

        // A click somewhere else closes it.
        test.point(0.0, 0.0);
        test.press();
        test.release();
        assert!(list(&test).is_some());
        test.point(300.0, 200.0);
        test.press();
        assert!(list(&test).is_none() && value(&test, id) == 1);
    }

    #[test]
    fn lists_are_used_without_a_mouse() {
        let mut test = Test::new();
        // There is no space below.
        let id = test.add(UiTemplate::Dropdown, 0.0, -280.0);
        let button = test.add(UiTemplate::Button, 0.0, -200.0);
        test.state_mut().select(Some(id));
        test.input.submit = true;
        test.frame();
        let open = list(&test).unwrap();
        assert_eq!(test.state().selected(), Some(open.items[0]));
        test.frame();
        assert!(middle(&test, open.items[0]).y > -265.0);
        for _ in 0..4 {
            test.input.direction = vec2(0.0, -1.0);
            test.frame();
            test.input.direction = Vec2::ZERO;
            test.frame();
        }
        assert_eq!(test.state().selected(), Some(open.items[2]));
        test.input.submit = true;
        test.frame();
        assert_eq!((value(&test, id), test.state().selected()), (2, Some(id)));
        test.input.submit = true;
        test.frame();
        assert_eq!(
            test.state().selected(),
            list(&test).map(|open| open.items[2])
        );
        test.input.cancel = true;
        test.frame();
        assert!(list(&test).is_none());
        assert_ne!(test.state().selected(), Some(button));
    }
}
