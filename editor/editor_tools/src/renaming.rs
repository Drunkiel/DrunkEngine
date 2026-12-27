use egui::{
    Key, Rect, TextEdit, Ui, UiBuilder,
    text::{CCursor, CCursorRange},
};

/// A text field in place of a name in a list.
pub struct Renaming<T> {
    pub item: T,
    name: String,
    /// The field has not been drawn yet, so it needs the keyboard focus.
    is_new: bool,
}

/// What to do after drawing the field.
pub enum RenamingResult {
    Continue,
    Cancel,
    Rename(String),
}

impl<T> Renaming<T> {
    pub fn new(item: T, name: String) -> Self {
        Self {
            item,
            name,
            is_new: true,
        }
    }

    pub fn show(&mut self, ui: &mut Ui, rect: Rect) -> RenamingResult {
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
        let edit = TextEdit::singleline(&mut self.name).desired_width(rect.width());
        let mut output = edit.show(&mut child);
        let response = &output.response;
        if self.is_new {
            self.is_new = false;
            response.request_focus();
            let end = CCursor::new(self.name.chars().count());
            let everything = CCursorRange::two(CCursor::new(0), end);
            output.state.cursor.set_char_range(Some(everything));
            output.state.store(ui.ctx(), response.id);
            return RenamingResult::Continue;
        }
        if response.has_focus() {
            return RenamingResult::Continue;
        }
        let name = self.name.trim();
        if name.is_empty() || ui.input(|input| input.key_pressed(Key::Escape)) {
            RenamingResult::Cancel
        } else {
            RenamingResult::Rename(name.to_owned())
        }
    }
}
