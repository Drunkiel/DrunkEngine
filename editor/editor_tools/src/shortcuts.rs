//! Keys of the windows that show the objects of the scene.

use egui::{Event, Key, Modifiers, Ui};
use engine_editor::SceneEditor;

/// Delete, Copy, Paste and Select All. Call only while the window has the focus and no
/// text is edited.
pub fn object_shortcuts(ui: &Ui, scene: &mut SceneEditor) {
    if ui.input(|i| i.key_pressed(Key::Delete)) {
        scene.delete_selection();
    }
    if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) {
        let all = scene.scene().descendants(None);
        scene.select_all(all);
    }
    // egui turns these keys into events of their own.
    if ui.input(|i| i.events.contains(&Event::Copy)) {
        let names = scene.copy_selection();
        if !names.is_empty() {
            // The key for pasting is only reported if there is text to paste.
            ui.ctx().copy_text(names.join("\n"));
        }
    }
    if ui.input(|i| {
        i.events
            .iter()
            .any(|event| matches!(event, Event::Paste(_)))
    }) {
        scene.paste();
    }
}
