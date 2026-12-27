use engine_project::sections::InputAxis;

/// The names of the keys in `KeyCode.cs`, in the same order.
const KEYS: [&str; 81] = [
    "None",
    "A",
    "B",
    "C",
    "D",
    "E",
    "F",
    "G",
    "H",
    "I",
    "J",
    "K",
    "L",
    "M",
    "N",
    "O",
    "P",
    "Q",
    "R",
    "S",
    "T",
    "U",
    "V",
    "W",
    "X",
    "Y",
    "Z",
    "Alpha0",
    "Alpha1",
    "Alpha2",
    "Alpha3",
    "Alpha4",
    "Alpha5",
    "Alpha6",
    "Alpha7",
    "Alpha8",
    "Alpha9",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
    "UpArrow",
    "DownArrow",
    "LeftArrow",
    "RightArrow",
    "Space",
    "Return",
    "Escape",
    "Tab",
    "Backspace",
    "Delete",
    "Insert",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Minus",
    "Equals",
    "LeftBracket",
    "RightBracket",
    "Backslash",
    "Semicolon",
    "Quote",
    "Comma",
    "Period",
    "Slash",
    "BackQuote",
    "LeftShift",
    "LeftControl",
    "LeftAlt",
    "Mouse0",
    "Mouse1",
    "Mouse2",
];

/// The number of a key by its name in the `KeyCode` enum of C#. Capital letters
/// are not required.
pub fn key_number(name: &str) -> Option<u8> {
    if name.is_empty() {
        return None;
    }
    let index = KEYS.iter().position(|key| key.eq_ignore_ascii_case(name))?;
    u8::try_from(index).ok().filter(|index| *index > 0)
}

/// A set of keys and mouse buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(transparent)]
pub struct KeySet([u64; 2]);

impl KeySet {
    /// `key` is from [`key_number`].
    pub fn insert(&mut self, key: u8) {
        if let Some(word) = self.0.get_mut(usize::from(key / 64)) {
            *word |= 1 << (key % 64);
        }
    }

    pub fn contains(self, key: u8) -> bool {
        self.0
            .get(usize::from(key / 64))
            .is_some_and(|word| word >> (key % 64) & 1 != 0)
    }

    fn extend(&mut self, other: Self) {
        self.0[0] |= other.0[0];
        self.0[1] |= other.0[1];
    }
}

/// What happened in the window of the game since the last frame it was drawn.
#[derive(Clone, Copy, Debug, Default)]
pub struct InputFrame {
    pub held: KeySet,
    /// Keys that were pressed, even if they were released again.
    pub pressed: KeySet,
    pub released: KeySet,
    /// In pixels from the bottom left corner.
    pub mouse: [f32; 2],
    pub scroll: [f32; 2],
    /// Size of the picture in pixels.
    pub screen: [f32; 2],
}

/// Collects input until the next update of the game, because the window may be
/// drawn more or less often than the game is updated.
#[derive(Debug, Default)]
pub struct GameInput {
    frame: InputFrame,
    last_mouse: Option<[f32; 2]>,
}

impl GameInput {
    pub fn add(&mut self, frame: InputFrame) {
        let mut pressed = self.frame.pressed;
        let mut released = self.frame.released;
        pressed.extend(frame.pressed);
        released.extend(frame.released);
        self.frame = InputFrame {
            pressed,
            released,
            scroll: [
                self.frame.scroll[0] + frame.scroll[0],
                self.frame.scroll[1] + frame.scroll[1],
            ],
            ..frame
        };
    }

    /// Call when the window loses the focus: keys do not stay pressed.
    pub fn release_all(&mut self) {
        self.frame.released.extend(self.frame.held);
        self.frame.held = KeySet::default();
    }

    /// The input for one update.
    pub(crate) fn take(&mut self) -> InputState {
        let frame = self.frame;
        self.frame.pressed = KeySet::default();
        self.frame.released = KeySet::default();
        self.frame.scroll = [0.0; 2];
        let last_mouse = self.last_mouse.replace(frame.mouse).unwrap_or(frame.mouse);
        InputState {
            held: frame.held,
            pressed: frame.pressed,
            released: frame.released,
            mouse: frame.mouse,
            mouse_delta: [
                frame.mouse[0] - last_mouse[0],
                frame.mouse[1] - last_mouse[1],
            ],
            scroll: frame.scroll,
            screen: frame.screen,
        }
    }
}

/// Input as scripts receive it. Must match `InputState` in `Native.cs`.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub(crate) struct InputState {
    pub held: KeySet,
    pressed: KeySet,
    released: KeySet,
    mouse: [f32; 2],
    mouse_delta: [f32; 2],
    scroll: [f32; 2],
    screen: [f32; 2],
}

/// The value of an axis from -1 to 1. `None` if there is no axis with this name.
/// Several axes with the same name are added up.
pub(crate) fn axis_value(axes: &[InputAxis], name: &str, held: KeySet) -> Option<f32> {
    let is_held = |key: &str| key_number(key).is_some_and(|key| held.contains(key));
    let mut value = None;
    for axis in axes.iter().filter(|axis| axis.name == name) {
        let sum = value.get_or_insert(0.0);
        if is_held(&axis.positive_key) {
            *sum += 1.0;
        }
        if is_held(&axis.negative_key) {
            *sum -= 1.0;
        }
    }
    value.map(|value: f32| value.clamp(-1.0, 1.0))
}

#[cfg(test)]
mod tests {
    use engine_project::sections::InputSettings;

    use super::*;

    #[test]
    fn keys_match_the_enum_in_csharp() {
        let source = include_str!("../../../managed/Engine.API/KeyCode.cs");
        let start = source.find('{').unwrap() + 1;
        let end = source.find('}').unwrap();
        let names: Vec<_> = source[start..end]
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .collect();
        assert_eq!(names, KEYS);
    }

    #[test]
    fn short_presses_reach_the_next_update_once() {
        let space = key_number("space").unwrap();
        let mut keys = KeySet::default();
        keys.insert(space);
        let mut input = GameInput::default();
        input.add(InputFrame {
            pressed: keys,
            released: keys,
            mouse: [5.0, 5.0],
            ..Default::default()
        });
        input.add(InputFrame {
            mouse: [8.0, 4.0],
            ..Default::default()
        });
        let state = input.take();
        assert!(state.pressed.contains(space) && state.released.contains(space));
        assert!(!state.held.contains(space));
        input.add(InputFrame {
            held: keys,
            mouse: [9.0, 4.0],
            ..Default::default()
        });
        input.release_all();
        let state = input.take();
        assert!(!state.pressed.contains(space) && state.released.contains(space));
        assert_eq!(state.mouse_delta, [1.0, 0.0]);
    }

    #[test]
    fn axes_come_from_the_settings() {
        let axes = InputSettings::default().axes;
        let mut held = KeySet::default();
        held.insert(key_number("D").unwrap());
        assert_eq!(axis_value(&axes, "Horizontal", held), Some(1.0));
        held.insert(key_number("A").unwrap());
        assert_eq!(axis_value(&axes, "Horizontal", held), Some(0.0));
        assert_eq!(axis_value(&axes, "Other", held), None);
    }
}
