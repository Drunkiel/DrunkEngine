//! Writing in input fields.

use bevy_ecs::entity::Entity;
use glam::{Vec2, vec2};

use super::{PlacedCanvas, Popup, UiMessageKind, UiState, Update, is_usable};
use crate::{
    ObjectId, Scene,
    assets::Assets,
    ui::{
        ContentType, Element, FieldView, InputField, LineType, PlacedText, Text, TextCache,
        TextOverride,
    },
};

/// A key that changes the text or the place in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKey {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Backspace,
    Delete,
    Enter,
    Escape,
    Tab,
}

/// What the player does with the keyboard while a field is edited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextEvent {
    /// Letters, or a text from the clipboard.
    Insert(String),
    Key {
        key: EditKey,
        /// Extends the selection.
        shift: bool,
        /// Goes over whole words.
        word: bool,
    },
    SelectAll,
    Copy,
    Cut,
}

/// The field in which the player writes.
#[derive(Clone, Debug)]
pub(super) struct Editing {
    pub field: ObjectId,
    /// The letter before which writing goes on.
    caret: usize,
    /// The other end of the selection.
    anchor: usize,
    /// How far the text is moved to the left and up.
    scroll: Vec2,
    /// The text before.
    original: String,
    /// When the caret was moved last.
    since: f64,
}

impl Editing {
    fn selection(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }
}

/// How a field is shown, with the caret if it is edited.
pub(crate) fn field_view(scene: &Scene, entity: Entity, field: &InputField) -> FieldView {
    let state = scene.world().get_resource::<UiState>();
    let id = scene.id_of(entity);
    let editing = state.and_then(|state| {
        let editing = state.editing.as_ref();
        editing.filter(|editing| Some(editing.field) == id)
    });
    view(field, editing, state.map_or(0.0, |state| state.time))
}

fn view(field: &InputField, editing: Option<&Editing>, time: f64) -> FieldView {
    let is_visible = |editing: &&Editing| {
        let halves = (time - editing.since) * f64::from(field.caret_blink_rate.max(0.0)) * 2.0;
        halves as i64 % 2 == 0
    };
    let selection = editing.map(Editing::selection);
    FieldView {
        is_multi_line: field.is_multi_line(),
        scroll: editing.map_or(Vec2::ZERO, |editing| editing.scroll),
        caret: editing.filter(is_visible).map(|editing| editing.caret),
        caret_width: field.caret_width,
        caret_color: field.caret_color,
        selection: selection.filter(|(start, end)| start < end),
        selection_color: field.selection_color,
    }
}

/// What can be added to a text at a place.
fn allowed(field: &InputField, before: &[char], after: &[char], new: &str) -> Vec<char> {
    let mut result: Vec<char> = Vec::new();
    let limit = usize::try_from(field.character_limit).unwrap_or(0);
    let has = |result: &[char], wanted: char| {
        let mut all = before.iter().chain(result).chain(after);
        all.any(|letter| *letter == wanted)
    };
    let new = new.replace("\r\n", "\n");
    for mut letter in new.chars() {
        if limit > 0 && before.len() + after.len() + result.len() >= limit {
            break;
        }
        let is_first = before.is_empty() && result.is_empty();
        let is_possible = match field.content_type {
            _ if letter == '\n' || letter == '\r' => {
                letter = '\n';
                field.is_multi_line()
            }
            _ if letter.is_control() => false,
            ContentType::Standard | ContentType::Password => true,
            ContentType::Alphanumeric => letter.is_alphanumeric(),
            ContentType::Integer | ContentType::Decimal => {
                let is_decimal = field.content_type == ContentType::Decimal;
                if letter == ',' {
                    letter = '.';
                }
                match letter {
                    '-' => is_first && !after.contains(&'-'),
                    '.' => is_decimal && !has(&result, '.'),
                    _ => letter.is_ascii_digit(),
                }
            }
            ContentType::Email => match letter {
                '@' => !has(&result, '@'),
                _ => letter.is_ascii_alphanumeric() || ".!#$%&'*+-/=?^_`{|}~".contains(letter),
            },
        };
        if is_possible {
            result.push(letter);
        }
    }
    result
}

fn word_before(text: &[char], index: usize) -> usize {
    let mut index = index.min(text.len());
    while index > 0 && text[index - 1].is_whitespace() {
        index -= 1;
    }
    while index > 0 && !text[index - 1].is_whitespace() {
        index -= 1;
    }
    index
}

fn word_after(text: &[char], index: usize) -> usize {
    let mut index = index.min(text.len());
    while index < text.len() && !text[index].is_whitespace() {
        index += 1;
    }
    while index < text.len() && text[index].is_whitespace() {
        index += 1;
    }
    index
}

/// The letters around a place that are not spaces.
fn word_at(text: &[char], index: usize) -> (usize, usize) {
    let index = index.min(text.len());
    let is_space = |letter: &char| letter.is_whitespace();
    let start = text[..index]
        .iter()
        .rposition(is_space)
        .map_or(0, |i| i + 1);
    let end = text[index..].iter().position(is_space);
    (start, end.map_or(text.len(), |length| index + length))
}

impl UiState {
    /// The field in which the player writes.
    pub fn edited(&self) -> Option<ObjectId> {
        self.editing.as_ref().map(|editing| editing.field)
    }

    /// Begins to edit a field in the next frame, or ends editing.
    pub fn edit(&mut self, field: Option<ObjectId>) {
        self.edit_request = Some(field);
    }

    /// The text that the player has copied since the last call, for the clipboard.
    pub fn take_copied(&mut self) -> Option<String> {
        self.copied.take()
    }
}

impl Update<'_> {
    pub(super) fn field(&self, id: ObjectId) -> Option<&InputField> {
        self.scene.component::<InputField>(id)
    }

    /// The text of a field where it is shown.
    fn placed_field(&self, id: ObjectId) -> Option<(PlacedText, Element, &PlacedCanvas)> {
        let field = self.field(id)?;
        let text = self.scene.entity(field.text_component.get()?)?;
        let (canvas, element) = self.canvases.iter().find_map(|canvas| {
            let element = canvas.layout.get(text)?;
            Some((canvas, *element))
        })?;
        let world = self.scene.world();
        let editing = self.state.editing.as_ref().filter(|e| e.field == id);
        let shown = TextOverride {
            text: field.displayed(),
            field: Some(view(field, editing, self.input.time)),
        };
        let mut system = world.resource::<TextCache>().lock();
        let placed = PlacedText::new(
            &mut system,
            world.resource::<Assets>(),
            world.get::<Text>(text)?,
            Some(&shown),
            [element.min, element.max],
        )?;
        Some((placed, element, canvas))
    }

    pub(super) fn begin_edit(&mut self, id: ObjectId, by_gamepad: bool) {
        if self.state.edited() == Some(id) || !is_usable(self.scene, id) {
            return;
        }
        self.end_edit(false);
        let Some(field) = self.field(id) else {
            return;
        };
        let has_keyboard = by_gamepad && field.on_screen_keyboard && !field.read_only;
        let length = field.text.chars().count();
        let original = field.text.clone();
        self.state.select(Some(id));
        self.state.editing = Some(Editing {
            field: id,
            caret: length,
            anchor: 0,
            scroll: Vec2::ZERO,
            original,
            since: self.input.time,
        });
        if has_keyboard {
            // Writing goes on at the end.
            self.move_caret(length, false);
            self.open_keyboard(id);
        }
    }

    pub(super) fn end_edit(&mut self, is_submitted: bool) {
        let Some(editing) = self.state.editing.take() else {
            return;
        };
        if matches!(self.state.popup, Some(Popup::Keyboard(_))) {
            self.close_popup();
            self.state.select(Some(editing.field));
        }
        let value = f32::from(u8::from(is_submitted));
        self.state
            .send(UiMessageKind::EndEdit, editing.field, |message| {
                message.value = value;
            });
    }

    /// Follows wishes of scripts, and ends editing if something else was selected.
    pub(super) fn check_editing(&mut self) {
        if let Some(request) = self.state.edit_request.take() {
            match request {
                Some(id) => self.begin_edit(id, false),
                None => self.end_edit(false),
            }
        }
        let Some(id) = self.state.edited() else {
            return;
        };
        let has_keyboard = matches!(self.state.popup, Some(Popup::Keyboard(_)));
        let is_left = self.state.selected != Some(id) && !has_keyboard;
        if is_left || !is_usable(self.scene, id) || self.field(id).is_none() {
            self.end_edit(false);
        }
        // Scripts may have changed the text.
        let length = self.field(id).map_or(0, |field| field.text.chars().count());
        if let Some(editing) = &mut self.state.editing {
            editing.caret = editing.caret.min(length);
            editing.anchor = editing.anchor.min(length);
        }
    }

    /// Moves the caret to the pointer. `clicks` tells how often it was pressed there.
    pub(super) fn point_caret(&mut self, id: ObjectId, clicks: i32, extends: bool) {
        let Some((placed, element, canvas)) = self.placed_field(id) else {
            return;
        };
        let Some(place) = canvas.local_pointer(&element) else {
            return;
        };
        let index = placed.index_at(place);
        self.move_caret(index, extends);
        if clicks < 2 || extends {
            return;
        }
        let text: Vec<char> = self
            .field(id)
            .map_or(Vec::new(), |f| f.text.chars().collect());
        let (start, end) = if clicks == 2 {
            word_at(&text, index)
        } else {
            (0, text.len())
        };
        self.move_caret(start, false);
        self.move_caret(end, true);
    }

    fn move_caret(&mut self, index: usize, extends: bool) {
        let time = self.input.time;
        if let Some(editing) = &mut self.state.editing {
            editing.caret = index;
            if !extends {
                editing.anchor = index;
            }
            editing.since = time;
        }
    }

    /// Lets the player write. Returns whether the keyboard belongs to a field in this frame.
    pub(super) fn write(&mut self) -> bool {
        let is_editing = self.state.editing.is_some();
        for event in &self.input.text {
            if self.state.editing.is_none() {
                break;
            }
            self.text_event(event);
        }
        is_editing
    }

    pub(super) fn text_event(&mut self, event: &TextEvent) {
        let Some(editing) = self.state.editing.clone() else {
            return;
        };
        let Some(field) = self.field(editing.field).cloned() else {
            return;
        };
        let text: Vec<char> = field.text.chars().collect();
        let (start, end) = editing.selection();
        let (start, end) = (start.min(text.len()), end.min(text.len()));
        let has_selection = start < end;
        match event {
            TextEvent::Insert(new) => self.replace(&field, &text, (start, end), new),
            TextEvent::SelectAll => {
                self.move_caret(0, false);
                self.move_caret(text.len(), true);
            }
            TextEvent::Copy | TextEvent::Cut => {
                // Passwords stay where they are.
                if has_selection && field.content_type != ContentType::Password {
                    self.state.copied = Some(text[start..end].iter().collect());
                    if *event == TextEvent::Cut {
                        self.replace(&field, &text, (start, end), "");
                    }
                }
            }
            TextEvent::Key { key, shift, word } => {
                let (shift, word) = (*shift, *word);
                let caret = editing.caret.min(text.len());
                match key {
                    EditKey::Backspace | EditKey::Delete => {
                        let range = match (has_selection, key, word) {
                            (true, ..) => (start, end),
                            (_, EditKey::Backspace, false) => (caret.saturating_sub(1), caret),
                            (_, EditKey::Backspace, true) => (word_before(&text, caret), caret),
                            (.., false) => (caret, (caret + 1).min(text.len())),
                            (.., true) => (caret, word_after(&text, caret)),
                        };
                        self.replace(&field, &text, range, "");
                    }
                    EditKey::Enter => {
                        let is_new_line = match field.line_type {
                            LineType::SingleLine => false,
                            LineType::MultiLineSubmit => shift,
                            LineType::MultiLineNewline => true,
                        };
                        if is_new_line {
                            self.replace(&field, &text, (start, end), "\n");
                        } else {
                            self.end_edit(true);
                        }
                    }
                    EditKey::Escape => {
                        if !field.read_only {
                            self.set_text(editing.field, &editing.original);
                        }
                        self.end_edit(false);
                    }
                    EditKey::Tab => self.next_field(editing.field, shift),
                    EditKey::Left if has_selection && !shift => self.move_caret(start, false),
                    EditKey::Right if has_selection && !shift => self.move_caret(end, false),
                    EditKey::Left if word => self.move_caret(word_before(&text, caret), shift),
                    EditKey::Right if word => self.move_caret(word_after(&text, caret), shift),
                    EditKey::Left => self.move_caret(caret.saturating_sub(1), shift),
                    EditKey::Right => self.move_caret((caret + 1).min(text.len()), shift),
                    EditKey::Up | EditKey::Down | EditKey::Home | EditKey::End => {
                        let index = self
                            .placed_field(editing.field)
                            .map(|(placed, ..)| other_line(&placed, *key, caret));
                        self.move_caret(index.unwrap_or(caret), shift);
                    }
                }
            }
        }
    }

    fn replace(
        &mut self,
        field: &InputField,
        text: &[char],
        (start, end): (usize, usize),
        new: &str,
    ) {
        let Some(id) = self.state.edited().filter(|_| !field.read_only) else {
            return;
        };
        let (before, after) = (&text[..start], &text[end..]);
        let new = allowed(field, before, after, new);
        let caret = start + new.len();
        let all: String = before.iter().chain(&new).chain(after).collect();
        self.set_text(id, &all);
        self.move_caret(caret, false);
    }

    fn set_text(&mut self, id: ObjectId, text: &str) {
        if self.field(id).is_none_or(|field| field.text == text) {
            return;
        }
        self.scene
            .edit_component(id, |field: &mut InputField| field.text = text.to_owned());
        self.state.send(UiMessageKind::ValueChanged, id, |_| {});
    }

    /// Goes on to the next control, and edits it if it is a field, too.
    fn next_field(&mut self, id: ObjectId, is_backwards: bool) {
        self.end_edit(false);
        let sign = if is_backwards { -1.0 } else { 1.0 };
        let ways = [vec2(0.0, -sign), vec2(sign, 0.0)];
        let next = ways.into_iter().find_map(|way| self.next_control(id, way));
        if let Some(next) = next {
            self.state.select(Some(next));
            self.state.reveal = Some(next);
            self.begin_edit(next, false);
        }
    }

    /// Moves the text of the edited field so that the caret is seen.
    pub(super) fn follow_caret(&mut self) {
        let Some(id) = self.state.edited() else {
            return;
        };
        let width = self.field(id).map_or(0.0, |field| field.caret_width);
        let Some((placed, element, _)) = self.placed_field(id) else {
            return;
        };
        let Some(editing) = &mut self.state.editing else {
            return;
        };
        let [bottom, top] = placed.caret(editing.caret);
        let mut scroll = editing.scroll;
        if bottom.x > element.max.x - width {
            scroll.x += bottom.x - element.max.x + width;
        } else if bottom.x < element.min.x {
            scroll.x -= element.min.x - bottom.x;
        }
        if top.y > element.max.y {
            scroll.y -= top.y - element.max.y;
        } else if bottom.y < element.min.y {
            scroll.y += element.min.y - bottom.y;
        }
        // Spaces at the end of a line do not count for the size of the text.
        let carets = placed.layout.carets.iter().map(|caret| caret.x);
        let size = vec2(carets.fold(0.0, f32::max) + width, placed.layout.size.y);
        let largest = (size - element.size()).max(Vec2::ZERO);
        editing.scroll = scroll.clamp(Vec2::ZERO, largest);
    }
}

/// The place above or below another one, or at an end of its line.
fn other_line(placed: &PlacedText, key: EditKey, index: usize) -> usize {
    let layout = &placed.layout;
    let caret = layout.caret(index);
    let last = layout.carets.len().saturating_sub(1);
    let is_in_line = |other: &crate::ui::Caret| other.line == caret.line;
    match key {
        EditKey::Home => layout.carets.iter().position(is_in_line).unwrap_or(0),
        EditKey::End => layout.carets.iter().rposition(is_in_line).unwrap_or(last),
        EditKey::Up if caret.line == 0 => 0,
        EditKey::Down if caret.line as usize + 1 >= layout.lines.len() => last,
        _ => {
            let line = if key == EditKey::Up {
                caret.line - 1
            } else {
                caret.line + 1
            };
            let x = placed.line_offset(caret.line) + caret.x;
            layout.index_in_line(line, x, |line| placed.line_offset(line))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::Test, *};
    use crate::{templates::UiTemplate, ui::events::UiMessageKind::*};

    fn insert(text: &str) -> TextEvent {
        TextEvent::Insert(text.to_owned())
    }

    fn key(key: EditKey) -> TextEvent {
        TextEvent::Key {
            key,
            shift: false,
            word: false,
        }
    }

    fn text(test: &Test, id: ObjectId) -> String {
        test.scene.component::<InputField>(id).unwrap().text.clone()
    }

    fn write(test: &mut Test, events: impl Into<Vec<TextEvent>>) -> Vec<(UiMessageKind, ObjectId)> {
        test.input.text = events.into();
        test.frame()
    }

    /// Clicks in the middle of the screen, where the field is.
    fn field(test: &mut Test) -> ObjectId {
        let id = test.add(UiTemplate::InputField, 0.0, 0.0);
        test.point(0.0, 0.0);
        test.press();
        test.release();
        assert_eq!(test.state().edited(), Some(id));
        id
    }

    #[test]
    fn texts_are_written() {
        let mut test = Test::new();
        let id = field(&mut test);
        assert_eq!(
            write(&mut test, [insert("Hello"), insert(" you")]),
            [(ValueChanged, id), (ValueChanged, id)]
        );
        let shift = |key| TextEvent::Key {
            key,
            shift: true,
            word: true,
        };
        write(
            &mut test,
            [shift(EditKey::Left), TextEvent::Copy, insert("world")],
        );
        assert_eq!(text(&test, id), "Hello world");
        assert_eq!(test.state_mut().take_copied().as_deref(), Some("you"));
        write(
            &mut test,
            [key(EditKey::Home), key(EditKey::Delete), insert("J")],
        );
        assert_eq!(text(&test, id), "Jello world");
        // Return ends writing, and does not start it again.
        test.input.submit = true;
        assert_eq!(write(&mut test, [key(EditKey::Enter)]), [(EndEdit, id)]);
        assert_eq!(test.state().edited(), None);
        assert_eq!(test.state().selected(), Some(id));

        // Submit starts it, and Escape brings the old text back.
        test.input.submit = true;
        test.frame();
        write(&mut test, [insert("x")]);
        assert_eq!(text(&test, id), "x");
        write(&mut test, [key(EditKey::Escape)]);
        assert_eq!(text(&test, id), "Jello world");
    }

    #[test]
    fn letters_can_be_limited() {
        let mut field = InputField {
            character_limit: 5,
            ..Default::default()
        };
        let result = |field: &InputField, new: &str| -> String {
            allowed(field, &['1'], &['2'], new).iter().collect()
        };
        assert_eq!(result(&field, "a\nbcde"), "abc");
        field.line_type = LineType::MultiLineNewline;
        assert_eq!(result(&field, "a\r\nb"), "a\nb");
        field.content_type = ContentType::Decimal;
        assert_eq!(result(&field, "-3,x4."), "3.4");
        field.content_type = ContentType::Integer;
        assert_eq!(allowed(&field, &[], &['2'], "-5."), ['-', '5']);
        field.content_type = ContentType::Email;
        assert_eq!(result(&field, "ż@@."), "@.");
    }

    #[test]
    fn the_pointer_selects_letters() {
        let mut test = Test::new();
        let id = field(&mut test);
        write(&mut test, [insert("one two")]);
        // To the left of all letters, and with the button held to the right.
        test.point(-75.0, 0.0);
        test.press();
        test.point(300.0, 0.0);
        test.release();
        test.input.time += 1.0;
        write(&mut test, [insert("new words")]);
        assert_eq!(text(&test, id), "new words");
        // Two clicks take a word.
        test.point(-75.0, 0.0);
        for _ in 0..2 {
            test.press();
            test.release();
        }
        write(&mut test, [key(EditKey::Backspace)]);
        assert_eq!(text(&test, id), " words");
        // A click somewhere else ends writing.
        test.point(0.0, 200.0);
        assert!(test.press().contains(&(EndEdit, id)));
    }

    #[test]
    fn long_texts_scroll() {
        let mut test = Test::new();
        field(&mut test);
        write(&mut test, [insert(&"word ".repeat(30))]);
        let scroll = |test: &Test| test.state().editing.as_ref().unwrap().scroll;
        assert!(scroll(&test).x > 500.0);
        write(&mut test, [key(EditKey::Home)]);
        assert_eq!(scroll(&test), Vec2::ZERO);
    }

    #[test]
    fn lines_can_be_changed() {
        let mut test = Test::new();
        let id = test.add(UiTemplate::InputField, 0.0, 0.0);
        test.scene.edit_component(id, |field: &mut InputField| {
            field.line_type = LineType::MultiLineNewline;
        });
        test.state_mut().edit(Some(id));
        write(
            &mut test,
            [
                insert("one"),
                key(EditKey::Enter),
                insert("two"),
                key(EditKey::Up),
                insert("!"),
                key(EditKey::Down),
                key(EditKey::End),
                insert("?"),
            ],
        );
        assert_eq!(text(&test, id), "one!\ntwo?");
        test.state_mut().edit(None);
        assert_eq!(test.frame(), [(EndEdit, id)]);
    }

    #[test]
    fn tab_goes_to_the_next_field() {
        let mut test = Test::new();
        let first = field(&mut test);
        let second = test.add(UiTemplate::InputField, 0.0, -60.0);
        test.frame();
        write(&mut test, [key(EditKey::Tab), insert("b")]);
        assert_eq!(test.state().edited(), Some(second));
        let back = TextEvent::Key {
            key: EditKey::Tab,
            shift: true,
            word: false,
        };
        write(&mut test, [back, insert("a")]);
        assert_eq!([first, second].map(|id| text(&test, id)), ["a", "b"]);
    }
}
