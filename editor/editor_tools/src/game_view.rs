use egui::{Event, Key, PointerButton, Rect, Response, Sense, Ui};
use engine_editor::{
    EditorContext, EditorWindow, PlayState,
    engine_input::{InputFrame, KeySet, key_number},
    engine_scene::{glam::Vec2, render},
};

/// Shows the scene through the camera of the game, and passes keyboard and mouse to
/// the game.
#[derive(Default)]
pub struct GameView {
    /// Keys of the previous frame.
    held: KeySet,
}

impl EditorWindow for GameView {
    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let rect = ui.available_rect_before_wrap();
        if !rect.is_positive() {
            return;
        }
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        if ctx.scene().play_state() == PlayState::Playing && ctx.is_focused() {
            let input = self.read_input(ui, rect, &response);
            ctx.scene_mut().scripting_mut().input.add(input);
        } else if ctx.scene().scripting().input.is_focused() {
            self.held = KeySet::default();
            ctx.scene_mut().scripting_mut().input.release_all();
        }
        let size = (rect.size() * ui.ctx().pixels_per_point()).round();
        let screen = Vec2::new(size.x, size.y);
        ctx.scene_mut().set_screen_size(screen);
        match render::game_view(ctx.scene().scene(), screen) {
            Some(view) => ctx.show_scene(ui, rect, view),
            None => {
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "The scene has no active camera.",
                    egui::FontId::proportional(12.0),
                    ui.visuals().text_color(),
                );
            }
        }
    }
}

impl GameView {
    fn read_input(&mut self, ui: &Ui, rect: Rect, response: &Response) -> InputFrame {
        // Otherwise keys such as Space would also press the focused button.
        ui.memory_mut(|memory| {
            if let Some(focused) = memory.focused() {
                memory.surrender_focus(focused);
            }
        });
        let scale = ui.ctx().pixels_per_point();
        let is_over = response.contains_pointer() || response.dragged();
        ui.input(|input| {
            let mut held = KeySet::default();
            let mut pressed = KeySet::default();
            let mut released = KeySet::default();
            let add = |set: &mut KeySet, name: &str| {
                if let Some(key) = key_number(name) {
                    set.insert(key);
                }
            };
            for key in &input.keys_down {
                add(&mut held, key_name(*key));
            }
            for event in &input.events {
                if let Event::Key {
                    key,
                    pressed: is_pressed,
                    repeat: false,
                    ..
                } = event
                {
                    let set = if *is_pressed {
                        &mut pressed
                    } else {
                        &mut released
                    };
                    add(set, key_name(*key));
                }
            }
            // egui does not tell left and right apart, and has no events for these.
            let modifiers = [
                ("LeftShift", input.modifiers.shift),
                ("LeftControl", input.modifiers.ctrl),
                ("LeftAlt", input.modifiers.alt),
            ];
            let buttons = [
                ("Mouse0", PointerButton::Primary),
                ("Mouse1", PointerButton::Secondary),
                ("Mouse2", PointerButton::Middle),
            ]
            .map(|(name, button)| (name, is_over && input.pointer.button_down(button)));
            for (name, is_held) in modifiers.into_iter().chain(buttons) {
                let Some(key) = key_number(name) else {
                    continue;
                };
                if is_held {
                    held.insert(key);
                }
                match (self.held.contains(key), is_held) {
                    (false, true) => pressed.insert(key),
                    (true, false) => released.insert(key),
                    _ => {}
                }
            }
            self.held = held;

            let mouse = input.pointer.latest_pos().unwrap_or(rect.left_bottom());
            let scroll = if is_over {
                // In steps of the wheel, as scripts expect it.
                input.smooth_scroll_delta / 40.0
            } else {
                egui::Vec2::ZERO
            };
            InputFrame {
                held,
                pressed,
                released,
                mouse: [
                    (mouse.x - rect.left()) * scale,
                    (rect.bottom() - mouse.y) * scale,
                ],
                scroll: [scroll.x, scroll.y],
                screen: [rect.width() * scale, rect.height() * scale],
                is_mouse_inside: is_over,
            }
        })
    }
}

/// The name of a key in the `KeyCode` enum of C#. Empty for keys that it lacks.
pub fn key_name(key: Key) -> &'static str {
    match key {
        Key::Num0 => "Alpha0",
        Key::Num1 => "Alpha1",
        Key::Num2 => "Alpha2",
        Key::Num3 => "Alpha3",
        Key::Num4 => "Alpha4",
        Key::Num5 => "Alpha5",
        Key::Num6 => "Alpha6",
        Key::Num7 => "Alpha7",
        Key::Num8 => "Alpha8",
        Key::Num9 => "Alpha9",
        Key::ArrowUp => "UpArrow",
        Key::ArrowDown => "DownArrow",
        Key::ArrowLeft => "LeftArrow",
        Key::ArrowRight => "RightArrow",
        Key::Enter => "Return",
        Key::OpenBracket => "LeftBracket",
        Key::CloseBracket => "RightBracket",
        Key::Backslash => "Backslash",
        Key::Backtick => "BackQuote",
        // Letters, function keys and the rest have the same names.
        _ => key.name(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_keys_are_known() {
        for key in [
            Key::A,
            Key::Z,
            Key::Num0,
            Key::Num9,
            Key::F1,
            Key::F12,
            Key::Space,
            Key::Enter,
            Key::Escape,
            Key::Tab,
            Key::Backspace,
            Key::Delete,
            Key::Insert,
            Key::Home,
            Key::End,
            Key::PageUp,
            Key::PageDown,
            Key::ArrowUp,
            Key::ArrowDown,
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::Minus,
            Key::Equals,
            Key::OpenBracket,
            Key::CloseBracket,
            Key::Backslash,
            Key::Semicolon,
            Key::Quote,
            Key::Comma,
            Key::Period,
            Key::Slash,
            Key::Backtick,
        ] {
            assert!(key_number(key_name(key)).is_some(), "{key:?}");
        }
    }
}
