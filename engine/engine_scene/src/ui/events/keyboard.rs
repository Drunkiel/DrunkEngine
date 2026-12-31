//! The keyboard on the screen, for players with a gamepad.

use engine_assets::BuiltinSprite;
use glam::{Vec2, vec2};

use super::{EditKey, Popup, TextEvent, Update, scrolling::bounds_in};
use crate::{
    ObjectId,
    components::Color,
    templates::add_element,
    ui::{Button, Image, ImageType, RectTransform, Text, TextAnchor, canvas_of},
};

const COLUMNS: usize = 10;
/// The rows with letters. The keys below them are the same on every page.
const LETTER_ROWS: usize = 4;

/// The part of the canvas that the keyboard covers.
const HEIGHT: f32 = 0.42;
/// The width divided by the height.
const LARGEST_RATIO: f32 = 2.4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Letters,
    Symbols,
    Accents,
}

impl Page {
    fn letters(self) -> &'static str {
        match self {
            Self::Letters => "1234567890qwertyuiopasdfghjkl'zxcvbnm,.-",
            Self::Symbols => "1234567890@#$%&*()_+!?\"':;/\\|~<>[]{}=^€£",
            Self::Accents => "ąćęłńóśźżßäöüéèêëàâæáíúñçîïôûùåøčďěňřšťž",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    /// The number of the letter on the page.
    Letter(usize),
    Shift,
    Page(Page),
    Space,
    Edit(EditKey),
    Done,
}

/// The keys below the letters, with their names and widths in columns.
const LAST_ROW: [(Key, &str, f32); 8] = [
    (Key::Shift, "Shift", 1.25),
    (Key::Page(Page::Symbols), "?!#", 1.0),
    (Key::Page(Page::Accents), "ąéö", 1.0),
    (Key::Space, "Space", 2.5),
    (Key::Edit(EditKey::Left), "<", 0.75),
    (Key::Edit(EditKey::Right), ">", 0.75),
    (Key::Edit(EditKey::Backspace), "Delete", 1.25),
    (Key::Done, "Done", 1.5),
];

#[derive(Clone, Debug)]
pub(super) struct Keyboard {
    pub root: ObjectId,
    /// The buttons with their texts.
    keys: Vec<(ObjectId, Key, ObjectId)>,
    page: Page,
    is_shifted: bool,
}

impl Keyboard {
    fn letter(&self, index: usize) -> Option<char> {
        let letter = self.page.letters().chars().nth(index)?;
        if !self.is_shifted {
            return Some(letter);
        }
        let mut large = letter.to_uppercase();
        // Some letters have no large form that is a single one.
        match (large.next(), large.next()) {
            (Some(large), None) => Some(large),
            _ => Some(letter),
        }
    }
}

impl Update<'_> {
    pub(super) fn open_keyboard(&mut self, field: ObjectId) {
        let Some(canvas) = canvas_of(self.scene, field) else {
            return;
        };
        let elements = self.scene.entity(canvas).zip(self.scene.entity(field));
        let areas = elements.and_then(|(canvas, field)| {
            self.canvases.iter().find_map(|placed| {
                let canvas = placed.layout.get(canvas)?;
                Some((*canvas, bounds_in(placed.layout.get(field)?, canvas)))
            })
        });
        let Some((area, [min, max])) = areas else {
            return;
        };
        let size = area.size();
        let height = size.y * HEIGHT;
        let width = size.x.min(height * LARGEST_RATIO);
        let covers_field = min.y < area.min.y + height && max.y < area.max.y - height;
        let edge = if covers_field { 1.0 } else { 0.0 };
        let rect = RectTransform {
            anchor_min: vec2(0.5, edge),
            anchor_max: vec2(0.5, edge),
            pivot: vec2(0.5, edge),
            anchored_position: Vec2::ZERO,
            size_delta: vec2(width, height),
        };
        let background = Image {
            color: Color::new(0.13, 0.13, 0.14).with_alpha(0.96),
            ..Default::default()
        };
        let name = "On-Screen Keyboard";
        let root = add_element(self.scene, Some(canvas), name, rect, background);

        let mut keys = Vec::new();
        for index in 0..COLUMNS * LETTER_ROWS {
            let place = vec2((index % COLUMNS) as f32, (index / COLUMNS) as f32);
            keys.push(self.add_key(root, Key::Letter(index), "", place, 1.0));
        }
        let mut column = 0.0;
        for (key, name, width) in LAST_ROW {
            let place = vec2(column, LETTER_ROWS as f32);
            keys.push(self.add_key(root, key, name, place, width));
            column += width;
        }
        let first = keys.get(COLUMNS).map(|(id, ..)| *id);
        let keyboard = Keyboard {
            root,
            keys,
            page: Page::Letters,
            is_shifted: false,
        };
        self.label(&keyboard);
        self.state.popup = Some(Popup::Keyboard(keyboard));
        self.state.select(first);
    }

    /// `place` is the column and row.
    fn add_key(
        &mut self,
        root: ObjectId,
        key: Key,
        name: &str,
        place: Vec2,
        width: f32,
    ) -> (ObjectId, Key, ObjectId) {
        let grid = vec2(COLUMNS as f32, (LETTER_ROWS + 1) as f32);
        let corner = place / grid;
        let end = (place + vec2(width, 1.0)) / grid;
        let rect = RectTransform {
            anchor_min: vec2(corner.x, 1.0 - end.y),
            anchor_max: vec2(end.x, 1.0 - corner.y),
            size_delta: Vec2::splat(-6.0),
            ..Default::default()
        };
        let is_letter = matches!(key, Key::Letter(_));
        let brightness = if is_letter { 0.32 } else { 0.24 };
        let image = Image {
            sprite: BuiltinSprite::Panel.into(),
            image_type: ImageType::Sliced,
            ..Default::default()
        };
        let color = |value: f32| Color::new(value, value, value);
        let button = Button {
            normal_color: color(brightness),
            highlighted_color: color(brightness + 0.1),
            selected_color: Color::new(0.24, 0.48, 0.85),
            pressed_color: Color::new(0.16, 0.34, 0.62),
            fade_duration: 0.0,
            wrap_around: true,
            ..Default::default()
        };
        let object_name = if name.is_empty() { "Key" } else { name };
        let id = add_element(self.scene, Some(root), object_name, rect, (button, image));
        let text = Text {
            text: name.to_owned(),
            rich_text: false,
            color: Color::WHITE,
            alignment: TextAnchor::MiddleCenter,
            best_fit: true,
            min_size: 4.0,
            max_size: 60.0,
            wrap: false,
            raycast_target: false,
            ..Default::default()
        };
        let area = RectTransform {
            anchor_min: vec2(0.05, 0.22),
            anchor_max: vec2(0.95, 0.78),
            size_delta: Vec2::ZERO,
            ..Default::default()
        };
        let label = add_element(self.scene, Some(id), "Text", area, text);
        (id, key, label)
    }

    /// Shows the letters of the current page on the keys.
    fn label(&mut self, keyboard: &Keyboard) {
        for (id, key, label) in &keyboard.keys {
            let is_active = match key {
                Key::Letter(index) => {
                    let letter = keyboard
                        .letter(*index)
                        .map(String::from)
                        .unwrap_or_default();
                    self.scene
                        .edit_component(*label, |text: &mut Text| text.text = letter);
                    continue;
                }
                Key::Shift => keyboard.is_shifted,
                Key::Page(page) => keyboard.page == *page,
                _ => continue,
            };
            let color = if is_active {
                Color::new(0.36, 0.42, 0.5)
            } else {
                Color::new(0.24, 0.24, 0.24)
            };
            self.scene
                .edit_component(*id, |button: &mut Button| button.normal_color = color);
        }
    }

    pub(super) fn press_key(&mut self, mut keyboard: Keyboard, id: ObjectId) {
        let key = keyboard.keys.iter().find(|(other, ..)| *other == id);
        let Some((_, key, _)) = key.copied() else {
            return;
        };
        match key {
            Key::Letter(index) => {
                if let Some(letter) = keyboard.letter(index) {
                    self.text_event(&TextEvent::Insert(letter.to_string()));
                }
                // Only for one letter, as at the start of a name.
                keyboard.is_shifted = false;
            }
            Key::Shift => keyboard.is_shifted = !keyboard.is_shifted,
            Key::Page(page) => {
                keyboard.page = if keyboard.page == page {
                    Page::Letters
                } else {
                    page
                };
            }
            Key::Space => self.text_event(&TextEvent::Insert(" ".to_owned())),
            Key::Edit(key) => self.text_event(&TextEvent::Key {
                key,
                shift: false,
                word: false,
            }),
            Key::Done => {
                self.end_edit(true);
                return;
            }
        }
        self.label(&keyboard);
        self.state.popup = Some(Popup::Keyboard(keyboard));
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::Test, *};
    use crate::{
        templates::UiTemplate,
        ui::{InputField, events::UiMessageKind::*},
    };

    fn keyboard(test: &Test) -> Option<Keyboard> {
        match &test.state().popup {
            Some(Popup::Keyboard(keyboard)) => Some(keyboard.clone()),
            _ => None,
        }
    }

    fn submit(test: &mut Test) {
        test.input.is_gamepad = true;
        test.input.submit = true;
        test.frame();
    }

    fn go(test: &mut Test, x: f32, y: f32) {
        test.input.direction = vec2(x, y);
        test.frame();
        test.input.direction = Vec2::ZERO;
        test.frame();
    }

    #[test]
    fn pages_are_full() {
        for page in [Page::Letters, Page::Symbols, Page::Accents] {
            assert_eq!(page.letters().chars().count(), COLUMNS * LETTER_ROWS);
        }
        let width: f32 = LAST_ROW.iter().map(|(.., width)| width).sum();
        assert_eq!(width, COLUMNS as f32);
    }

    #[test]
    fn texts_are_written_with_a_gamepad() {
        let mut test = Test::new();
        let id = test.add(UiTemplate::InputField, 0.0, 0.0);
        let count = test.scene.descendants(None).len();
        let text = |test: &Test| test.scene.component::<InputField>(id).unwrap().text.clone();
        test.frame();
        test.state_mut().select(Some(id));
        submit(&mut test);
        let keys = keyboard(&test).unwrap().keys;
        assert_eq!(test.state().selected(), Some(keys[10].0));
        test.frame();
        submit(&mut test);
        go(&mut test, 1.0, 0.0);
        submit(&mut test);
        go(&mut test, 0.0, -1.0);
        submit(&mut test);
        assert_eq!(text(&test), "qws");
        // At the edge, the selection goes on at the other side.
        test.state_mut().select(Some(keys[10].0));
        test.frame();
        go(&mut test, -1.0, 0.0);
        assert_eq!(test.state().selected(), Some(keys[19].0));

        let press = |test: &mut Test, wanted: Key| {
            let key = keys.iter().find(|(_, key, _)| *key == wanted).unwrap();
            test.state_mut().select(Some(key.0));
            submit(test);
        };
        press(&mut test, Key::Edit(EditKey::Backspace));
        press(&mut test, Key::Shift);
        press(&mut test, Key::Page(Page::Accents));
        press(&mut test, Key::Letter(3));
        press(&mut test, Key::Letter(3));
        assert_eq!(text(&test), "qwŁł");
        press(&mut test, Key::Done);
        assert!(keyboard(&test).is_none());
        assert_eq!(test.state().selected(), Some(id));
        assert_eq!(test.scene.descendants(None).len(), count);

        // Cancel closes it as well.
        submit(&mut test);
        assert!(keyboard(&test).is_some());
        test.input.cancel = true;
        assert!(test.frame().contains(&(EndEdit, id)));
        assert!(keyboard(&test).is_none());
        // It can be turned off.
        test.scene.edit_component(id, |field: &mut InputField| {
            field.on_screen_keyboard = false;
        });
        submit(&mut test);
        assert!(keyboard(&test).is_none() && test.state().edited() == Some(id));
    }
}
