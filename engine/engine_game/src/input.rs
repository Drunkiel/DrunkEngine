use egui::{Event, ImeEvent, Key, PointerButton, Rect, Ui};
use engine_scene::{
    glam::{Vec2, vec2},
    ui::events::{EditKey, TextEvent},
};
use engine_scripting::engine_input::{InputFrame, KeySet, key_number};

const MOUSE_BUTTONS: [(&str, PointerButton); 3] = [
    ("Mouse0", PointerButton::Primary),
    ("Mouse1", PointerButton::Secondary),
    ("Mouse2", PointerButton::Middle),
];

/// What the player did in the window of a game since it was drawn last.
#[derive(Clone, Debug, Default)]
pub struct WindowInput {
    pub frame: InputFrame,
    /// For input fields.
    pub text: Vec<TextEvent>,
}

/// Turns the events of a window into the input of a game.
#[derive(Default)]
pub struct InputReader {
    /// Keys of the previous frame.
    held: KeySet,
}

impl InputReader {
    /// `rect` is where the picture of the game is shown, `screen` the size of the picture in
    /// pixels, and `is_over` tells whether the mouse belongs to it.
    pub fn read(&mut self, ui: &Ui, rect: Rect, screen: Vec2, is_over: bool) -> WindowInput {
        // Otherwise keys such as Space would also press the focused button.
        ui.memory_mut(|memory| {
            if let Some(focused) = memory.focused() {
                memory.surrender_focus(focused);
            }
        });
        let scale = screen / vec2(rect.width(), rect.height()).max(Vec2::splat(1e-3));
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
            let buttons = MOUSE_BUTTONS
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
            // A quick click can begin and end between two pictures.
            for event in &input.events {
                let Event::PointerButton {
                    button,
                    pressed: true,
                    ..
                } = event
                else {
                    continue;
                };
                let name = MOUSE_BUTTONS.iter().find(|(_, other)| other == button);
                if let Some(key) = name.and_then(|(name, _)| key_number(name))
                    && is_over
                    && !held.contains(key)
                    && !self.held.contains(key)
                {
                    pressed.insert(key);
                    released.insert(key);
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
            let frame = InputFrame {
                held,
                pressed,
                released,
                mouse: [
                    (mouse.x - rect.left()) * scale.x,
                    (rect.bottom() - mouse.y) * scale.y,
                ],
                scroll: [scroll.x, scroll.y],
                screen: screen.into(),
                is_mouse_inside: is_over,
            };
            let text = input.events.iter().filter_map(text_event).collect();
            WindowInput { frame, text }
        })
    }
}

fn text_event(event: &Event) -> Option<TextEvent> {
    let (key, modifiers) = match event {
        Event::Text(text) | Event::Paste(text) | Event::Ime(ImeEvent::Commit(text)) => {
            return Some(TextEvent::Insert(text.clone()));
        }
        Event::Copy => return Some(TextEvent::Copy),
        Event::Cut => return Some(TextEvent::Cut),
        // Also while it is held.
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => (key, modifiers),
        _ => return None,
    };
    let key = match key {
        Key::A if modifiers.command => return Some(TextEvent::SelectAll),
        Key::ArrowLeft => EditKey::Left,
        Key::ArrowRight => EditKey::Right,
        Key::ArrowUp => EditKey::Up,
        Key::ArrowDown => EditKey::Down,
        Key::Home => EditKey::Home,
        Key::End => EditKey::End,
        Key::Backspace => EditKey::Backspace,
        Key::Delete => EditKey::Delete,
        Key::Enter => EditKey::Enter,
        Key::Escape => EditKey::Escape,
        Key::Tab => EditKey::Tab,
        _ => return None,
    };
    Some(TextEvent::Key {
        key,
        shift: modifiers.shift,
        word: modifiers.ctrl || modifiers.alt,
    })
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
    use egui::{Context, Modifiers, RawInput, pos2, vec2 as egui_vec2};

    use super::*;

    /// What a game receives if all of this happens before one picture.
    fn read(events: Vec<Event>) -> WindowInput {
        let mut result = WindowInput::default();
        let rect = Rect::from_min_size(pos2(0.0, 0.0), egui_vec2(200.0, 100.0));
        let input = RawInput {
            screen_rect: Some(rect),
            events,
            ..Default::default()
        };
        let mut reader = InputReader::default();
        let mut output = Context::default().run_ui(input, |ui| {
            // The picture has twice as many pixels.
            result = reader.read(ui, rect, vec2(400.0, 200.0), true);
        });
        output.textures_delta.clear();
        result
    }

    #[test]
    fn quick_clicks_count() {
        let place = pos2(50.0, 25.0);
        let click = |pressed| Event::PointerButton {
            pos: place,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mouse = key_number("Mouse0").unwrap();
        let frame = read(vec![Event::PointerMoved(place), click(true), click(false)]).frame;
        assert!(frame.pressed.contains(mouse) && frame.released.contains(mouse));
        assert!(!frame.held.contains(mouse));
        assert_eq!(frame.mouse, [100.0, 150.0]);
        let frame = read(vec![Event::PointerMoved(place), click(true)]).frame;
        assert!(frame.held.contains(mouse) && !frame.released.contains(mouse));
    }

    #[test]
    fn writing_becomes_events() {
        let key = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let events = vec![
            Event::Text("ż".to_owned()),
            key(Key::Backspace, Modifiers::CTRL),
            key(Key::A, Modifiers::COMMAND),
            Event::Copy,
        ];
        let expected = [
            TextEvent::Insert("ż".to_owned()),
            TextEvent::Key {
                key: EditKey::Backspace,
                shift: false,
                word: true,
            },
            TextEvent::SelectAll,
            TextEvent::Copy,
        ];
        assert_eq!(read(events).text, expected);
    }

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
