use crate::{
    actions::{ActionData, ActionEvent, ActionSet, Values},
    asset::ActionAsset,
    controls::{DEAD_ZONE, DeviceLayout, dead_zone, layouts},
    devices::{DeviceId, Devices},
    gamepads::Gamepads,
    keys::{FIRST_MOUSE_BUTTON, GameInput, InputFrame, InputState},
};

/// The map of actions that controls user interfaces.
const UI_MAP: &str = "UI";

/// What the player wants to do in a user interface.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Navigation {
    /// X points right and Y up.
    pub direction: [f32; 2],
    pub submit: bool,
    pub cancel: bool,
}

/// The number of channels in the layout of gamepads.
const GAMEPAD_CHANNELS: usize = 18;

/// A gamepad in the current frame. Must match `GamepadState` in `Native.cs`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct GamepadState {
    /// In the order of the layout. Sticks have no dead zone yet.
    pub values: [f32; GAMEPAD_CHANNELS],
    /// One bit for every channel.
    pub pressed_this_frame: u32,
    pub released_this_frame: u32,
}

/// The input of a running game.
///
/// The window of the game adds what happens in it; [`update`](Self::update) turns that into
/// the state for one frame.
pub struct InputSystem {
    game: GameInput,
    devices: Devices,
    gamepads: Gamepads,
    sets: Vec<ActionSet>,
    /// For user interfaces without actions of their own.
    default_ui: ActionSet,
    time: f64,
    is_focused: bool,

    // Of the current frame:
    state: InputState,
    is_mouse_inside: bool,
    data: Vec<ActionData>,
    events: Vec<ActionEvent>,
    used_controls: Vec<String>,
    gamepad_states: Vec<GamepadState>,
}

impl Default for InputSystem {
    fn default() -> Self {
        Self {
            game: GameInput::default(),
            devices: Devices::default(),
            gamepads: Gamepads::default(),
            sets: Vec::new(),
            default_ui: default_ui(),
            time: 0.0,
            is_focused: false,
            state: InputState::default(),
            is_mouse_inside: false,
            data: Vec::new(),
            events: Vec::new(),
            used_controls: Vec::new(),
            gamepad_states: Vec::new(),
        }
    }
}

fn default_ui() -> ActionSet {
    let mut asset = ActionAsset::template("Default");
    asset.maps.retain(|map| map.name == UI_MAP);
    ActionSet::new(0, "default input actions".to_owned(), asset, 0)
}

impl InputSystem {
    /// Starts with these actions, all of them enabled, and without any input. An asset has an
    /// id and a name.
    pub fn start(&mut self, assets: impl IntoIterator<Item = (u64, String, ActionAsset)>) {
        self.game = GameInput::default();
        self.devices.release_all();
        self.devices.finish_update();
        self.default_ui = default_ui();
        self.time = 0.0;
        self.sets.clear();
        let mut first = 0;
        for (id, name, asset) in assets {
            let set = ActionSet::new(id, name, asset, first);
            first += set.len();
            self.sets.push(set);
        }
        self.data = vec![
            ActionData {
                flags: ActionData::ENABLED,
                ..Default::default()
            };
            first
        ];
        self.events.clear();
    }

    /// Adds what happened in the window of the game, which has the focus.
    pub fn add(&mut self, frame: InputFrame) {
        self.is_focused = true;
        self.game.add(frame);
    }

    /// Call when the window loses the focus: nothing stays pressed, and gamepads have no
    /// effect.
    pub fn release_all(&mut self) {
        self.is_focused = false;
        self.game.release_all();
        self.devices.release_all();
    }

    /// Whether the window of the game had the focus last.
    pub fn is_focused(&self) -> bool {
        self.is_focused
    }

    /// Calculates the state for the next frame of the game. `delta` is in real seconds.
    pub fn update(&mut self, delta: f64) {
        self.time += delta;
        self.state = self.game.take();
        self.is_mouse_inside = self.game.is_mouse_inside();
        self.read_keyboard_and_mouse();
        self.gamepads.poll(&mut self.devices, self.is_focused);
        self.update_actions();
        self.used_controls = self.devices.newly_used();
        self.read_gamepads();
        self.devices.find_last_used();
        self.devices.finish_update();
    }

    fn read_keyboard_and_mouse(&mut self) {
        let state = &self.state;
        let devices = &mut self.devices;
        let mut read = |device: DeviceId, first: u8, layout: &DeviceLayout| {
            for key in first..=u8::MAX {
                let channel = usize::from(key - first);
                let is_button = channel < usize::from(FIRST_MOUSE_BUTTON - 1) && first == 1
                    || channel < 3 && first == FIRST_MOUSE_BUTTON;
                if !is_button || channel >= layout.channel_count {
                    break;
                }
                if state.pressed.contains(key) {
                    devices.press(device, channel);
                }
                let is_held = state.held.contains(key);
                devices.set(device, channel, f32::from(u8::from(is_held)));
            }
        };
        read(Devices::KEYBOARD, 1, &layouts::keyboard());
        let mouse = layouts::mouse();
        read(Devices::MOUSE, FIRST_MOUSE_BUTTON, &mouse);
        for (name, value) in [
            ("position", state.mouse),
            ("delta", state.mouse_delta),
            ("scroll", state.scroll),
        ] {
            if let Some(channel) = mouse.channel(name) {
                devices.set(Devices::MOUSE, channel, value[0]);
                devices.set(Devices::MOUSE, channel + 1, value[1]);
            }
        }
    }

    fn update_actions(&mut self) {
        self.events.clear();
        // Actions get two updates if a button was pressed and released within the frame, so
        // that nothing is lost at a low frame rate.
        let short: Vec<_> = self
            .devices
            .iter()
            .filter_map(|device| Some((device.id, device.short_presses()?)))
            .collect();
        let mut ignored = Vec::new();
        let sets = self.sets.iter_mut().map(|set| (set, true));
        for (set, is_reported) in sets.chain([(&mut self.default_ui, false)]) {
            let events = if is_reported {
                &mut self.events
            } else {
                &mut ignored
            };
            set.begin_frame();
            for is_final in [false, true] {
                if !is_final && short.is_empty() {
                    continue;
                }
                let values = Values {
                    devices: &self.devices,
                    replaced: if is_final { &[] } else { &short },
                    is_final,
                    is_previous: false,
                    now: self.time,
                };
                set.update(&values, events);
            }
        }
        self.data.clear();
        self.data.extend(self.sets.iter().flat_map(ActionSet::data));
    }

    fn read_gamepads(&mut self) {
        self.gamepad_states.clear();
        for device in self.devices.of_kind("Gamepad") {
            let mut state = GamepadState::default();
            for (target, value) in state.values.iter_mut().zip(device.values()) {
                *target = *value;
            }
            for control in &device.layout.controls {
                let channel = control.channel;
                if control.kind == crate::ControlKind::Button {
                    if device.was_pressed(channel) {
                        state.pressed_this_frame |= 1 << channel;
                    }
                    if device.was_released(channel) {
                        state.released_this_frame |= 1 << channel;
                    }
                }
            }
            self.gamepad_states.push(state);
        }
    }

    // The current frame

    /// Keyboard and mouse as numbered keys.
    pub fn state(&self) -> &InputState {
        &self.state
    }

    /// Real seconds since the game started.
    pub fn time(&self) -> f64 {
        self.time
    }

    /// Whether the mouse is over the picture of the game.
    pub fn is_mouse_inside(&self) -> bool {
        self.is_mouse_inside
    }

    /// The states of all actions, in the order of the assets.
    pub fn actions(&self) -> &[ActionData] {
        &self.data
    }

    /// What happened to the actions, in order.
    pub fn events(&self) -> &[ActionEvent] {
        &self.events
    }

    /// Paths of the controls that were pressed or moved, for choosing a new binding.
    pub fn used_controls(&self) -> &[String] {
        &self.used_controls
    }

    pub fn gamepads(&self) -> &[GamepadState] {
        &self.gamepad_states
    }

    pub fn devices(&self) -> &Devices {
        &self.devices
    }

    /// The kind of the device that the player used last, for example `Gamepad`.
    pub fn last_used_device(&self) -> &'static str {
        self.devices
            .last_used()
            .map_or("Keyboard", |device| device.layout.name)
    }

    /// The right stick of the gamepad that was moved the most, for scrolling.
    pub fn right_stick(&self) -> [f32; 2] {
        let layout = layouts::gamepad();
        let mut controls = layout.controls.iter();
        let Some(control) = controls.find(|control| control.name == "rightStick") else {
            return [0.0; 2];
        };
        let sticks = self.gamepad_states.iter().map(|state| {
            let value = |offset| state.values.get(control.channel + offset);
            let [x, y] = [0, 1].map(|offset| value(offset).copied().unwrap_or(0.0));
            dead_zone([x, y], DEAD_ZONE)
        });
        let length = |[x, y]: &[f32; 2]| x.hypot(*y);
        let largest = sticks.max_by(|a, b| length(a).total_cmp(&length(b)));
        largest.unwrap_or_default()
    }

    /// Comes from the map `UI` of an asset, or from actions of the engine if it has none.
    pub fn navigation(&self, asset: u64) -> Navigation {
        let mut sets = self.sets.iter();
        let set = sets
            .find(|set| set.id == asset && set.has_map(UI_MAP))
            .unwrap_or(&self.default_ui);
        let find = |action| set.find(UI_MAP, action).unwrap_or_default();
        let is_pressed = |action| find(action).has(ActionData::PERFORMED_THIS_FRAME);
        Navigation {
            direction: find("Navigate").value,
            submit: is_pressed("Submit"),
            cancel: is_pressed("Cancel"),
        }
    }

    // Changes by scripts

    /// The assets with their ids, names, contents and the position of their first action.
    pub fn assets(&self) -> impl Iterator<Item = (u64, &str, &ActionAsset, usize)> {
        self.sets
            .iter()
            .map(|set| (set.id, set.name.as_str(), &set.asset, set.first))
    }

    /// `action` is the position among the actions of all assets.
    pub fn set_enabled(&mut self, action: usize, is_enabled: bool) {
        for set in &mut self.sets {
            if (set.first..set.first + set.len()).contains(&action) {
                set.set_enabled(action - set.first, is_enabled);
            }
        }
    }

    /// Uses another control for a binding, or the one in the file again.
    pub fn set_override(&mut self, asset: u64, map: usize, binding: usize, path: Option<String>) {
        if let Some(set) = self.sets.iter_mut().find(|set| set.id == asset) {
            set.set_override(map, binding, path);
        }
    }

    /// The controls of gamepads that were used since the last call, while no game is
    /// running.
    pub fn listen_to_gamepads(&mut self) -> Vec<String> {
        self.gamepads.poll(&mut self.devices, true);
        let mut used = self.devices.newly_used();
        used.retain(|path| path.starts_with("<Gamepad>"));
        self.devices.finish_update();
        used
    }

    /// Sets a control of a device as if the player did it.
    #[doc(hidden)]
    pub fn simulate(&mut self, layout: &str, control: &str, value: [f32; 2]) {
        let device = self.devices.of_kind(layout).next();
        let found = device.and_then(|device| {
            let control = device.layout.control(control)?;
            Some((device.id, control.channel, control.kind.is_vector()))
        });
        if let Some((id, channel, is_vector)) = found {
            self.devices.set(id, channel, value[0]);
            if is_vector {
                self.devices.set(id, channel + 1, value[1]);
            }
        }
    }

    /// Connects a gamepad that only [`simulate`](Self::simulate) uses.
    #[doc(hidden)]
    pub fn simulate_gamepad(&mut self) {
        self.devices.add(layouts::gamepad(), "Simulated");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ActionKind, ActionMap, CompositeKind, KeySet, key_number};

    fn system(asset: ActionAsset) -> InputSystem {
        let mut system = InputSystem::default();
        system.start([(7, "Test".to_owned(), asset)]);
        system.update(0.01);
        system
    }

    /// The input for a frame in which keys are held.
    fn hold(system: &mut InputSystem, keys: &[&str]) {
        let mut held = KeySet::default();
        for key in keys {
            held.insert(key_number(key).unwrap());
        }
        system.add(InputFrame {
            held,
            ..Default::default()
        });
        system.update(0.01);
    }

    fn data(system: &InputSystem, name: &str) -> ActionData {
        system.sets[0].find("Player", name).unwrap()
    }

    /// Phases of all events for an action.
    fn phases(system: &InputSystem, name: &str) -> Vec<i32> {
        let mut actions = system.sets[0].asset.maps[0].actions.iter();
        let index = actions.position(|action| action.name == name).unwrap() as i32;
        let events = system.events().iter().filter(|e| e.action == index);
        events.map(|event| event.phase).collect()
    }

    #[test]
    fn layout_and_state_have_the_same_size() {
        assert_eq!(layouts::gamepad().channel_count, GAMEPAD_CHANNELS);
    }

    #[test]
    fn keys_make_a_direction() {
        let mut system = system(ActionAsset::template("Test"));
        hold(&mut system, &["W"]);
        assert_eq!(data(&system, "Move").value, [0.0, 1.0]);
        assert_eq!(phases(&system, "Move"), [1, 2]);
        hold(&mut system, &["W", "D"]);
        let [x, y] = data(&system, "Move").value;
        assert!((x.hypot(y) - 1.0).abs() < 1e-6 && x == y);
        assert_eq!(phases(&system, "Move"), [2]);
        hold(&mut system, &["W", "D"]);
        assert!(phases(&system, "Move").is_empty());
        hold(&mut system, &[]);
        assert_eq!(phases(&system, "Move"), [3]);
        assert_eq!(data(&system, "Move").value, [0.0, 0.0]);
    }

    #[test]
    fn buttons_are_pressed_once() {
        let mut system = system(ActionAsset::template("Test"));
        hold(&mut system, &["Space"]);
        let jump = data(&system, "Jump");
        assert!(jump.has(ActionData::PRESSED_THIS_FRAME) && jump.has(ActionData::PRESSED));
        hold(&mut system, &["Space"]);
        let jump = data(&system, "Jump");
        assert!(!jump.has(ActionData::PRESSED_THIS_FRAME) && jump.has(ActionData::PRESSED));
        // Everything is released when the window loses the focus.
        system.release_all();
        system.update(0.01);
        assert!(data(&system, "Jump").has(ActionData::RELEASED_THIS_FRAME));
        assert_eq!(phases(&system, "Jump"), [3]);
    }

    #[test]
    fn short_presses_are_not_lost() {
        let mut system = system(ActionAsset::template("Test"));
        let mut pressed = KeySet::default();
        pressed.insert(key_number("Space").unwrap());
        system.add(InputFrame {
            pressed,
            released: pressed,
            ..Default::default()
        });
        system.update(0.01);
        let jump = data(&system, "Jump");
        assert!(jump.has(ActionData::PRESSED_THIS_FRAME));
        assert!(jump.has(ActionData::RELEASED_THIS_FRAME));
        assert_eq!(phases(&system, "Jump"), [1, 2, 3]);
    }

    #[test]
    fn the_strongest_control_wins() {
        let mut system = system(ActionAsset::template("Test"));
        system.simulate_gamepad();
        system.simulate("Gamepad", "leftStick", [-0.5, 0.0]);
        system.update(0.01);
        let [x, _] = data(&system, "Move").value;
        assert!(x < -0.4 && x > -0.5, "{x}");
        assert_eq!(system.last_used_device(), "Gamepad");
        // The stick is held, but the key is stronger.
        system.is_focused = true;
        hold(&mut system, &["D"]);
        assert_eq!(data(&system, "Move").value, [1.0, 0.0]);
        assert_eq!(system.last_used_device(), "Keyboard");
        system.simulate("Gamepad", "rightTrigger", [0.3, 0.0]);
        hold(&mut system, &[]);
        assert_eq!(phases(&system, "Fire"), [1]);
        assert!(!data(&system, "Fire").has(ActionData::PRESSED));
        system.simulate("Gamepad", "rightTrigger", [0.9, 0.0]);
        hold(&mut system, &[]);
        assert_eq!(phases(&system, "Fire"), [2]);
        assert_eq!(system.gamepads()[0].pressed_this_frame, 1 << 7);
        assert_eq!(system.used_controls(), ["<Gamepad>/rightTrigger"]);
        // Slowly back: it does not start again on the way.
        for value in [0.3, 0.2, 0.0] {
            system.simulate("Gamepad", "rightTrigger", [value, 0.0]);
            hold(&mut system, &[]);
            let expected: &[i32] = if value == 0.3 { &[3] } else { &[] };
            assert_eq!(phases(&system, "Fire"), expected);
        }
    }

    #[test]
    fn movement_is_reported_in_every_frame() {
        let mut system = system(ActionAsset::template("Test"));
        for x in [10.0, 20.0, 30.0] {
            system.add(InputFrame {
                mouse: [x, 0.0],
                ..Default::default()
            });
            system.update(0.01);
        }
        assert_eq!(data(&system, "Look").value, [10.0, 0.0]);
        assert_eq!(phases(&system, "Look"), [2]);
        hold(&mut system, &[]);
        hold(&mut system, &[]);
        assert_eq!(phases(&system, "Look"), [3]);
    }

    #[test]
    fn bindings_can_be_replaced() {
        let mut system = system(ActionAsset::template("Test"));
        let map = &system.sets[0].asset.maps[0];
        let is_key = |b: &crate::Binding| b.path == "<Keyboard>/space";
        let binding = map.bindings.iter().position(is_key).unwrap();
        hold(&mut system, &["F"]);
        system.set_override(7, 0, binding, Some("<Keyboard>/f".to_owned()));
        // Keys that chose the binding do not trigger it at once.
        hold(&mut system, &["F"]);
        assert!(!data(&system, "Jump").has(ActionData::PRESSED));
        hold(&mut system, &["Space"]);
        assert!(!data(&system, "Jump").has(ActionData::PRESSED));
        hold(&mut system, &["F"]);
        assert!(data(&system, "Jump").has(ActionData::PRESSED));
        system.set_override(7, 0, binding, None);
        hold(&mut system, &["Space"]);
        assert!(data(&system, "Jump").has(ActionData::PRESSED));
    }

    #[test]
    fn disabled_actions_do_nothing() {
        let mut system = system(ActionAsset::template("Test"));
        hold(&mut system, &["W"]);
        system.set_enabled(0, false);
        hold(&mut system, &["W"]);
        assert_eq!(phases(&system, "Move"), [3]);
        assert!(data(&system, "Move").has(ActionData::RELEASED_THIS_FRAME));
        hold(&mut system, &["W"]);
        assert_eq!(data(&system, "Move"), ActionData::default());
        assert!(phases(&system, "Move").is_empty());
        system.set_enabled(0, true);
        hold(&mut system, &["W"]);
        assert_eq!(phases(&system, "Move"), [1, 2]);
    }

    #[test]
    fn modifiers_and_interactions() {
        let mut map = ActionMap::new("Player");
        map.add_action("Save", ActionKind::Button, "Button");
        map.add_composite("Save", CompositeKind::OneModifier);
        map.bindings[1].path = "<Keyboard>/leftCtrl".to_owned();
        map.bindings[2].path = "<Keyboard>/s".to_owned();
        map.add_action("Charge", ActionKind::Button, "Button");
        map.actions[1].interactions = "Hold(duration=0.025)".to_owned();
        map.add_binding("Charge", "<Keyboard>/c", "");
        let mut system = system(ActionAsset {
            maps: vec![map],
            ..Default::default()
        });
        hold(&mut system, &["S"]);
        assert!(!data(&system, "Save").has(ActionData::PRESSED));
        hold(&mut system, &["S", "LeftControl"]);
        assert!(data(&system, "Save").has(ActionData::PRESSED));

        hold(&mut system, &["C"]);
        assert_eq!(phases(&system, "Charge"), [1]);
        hold(&mut system, &["C"]);
        assert!(phases(&system, "Charge").is_empty());
        hold(&mut system, &["C"]);
        hold(&mut system, &["C"]);
        assert_eq!(data(&system, "Charge").phase, ActionData::PERFORMED);
        hold(&mut system, &[]);
        assert_eq!(phases(&system, "Charge"), [3]);
        assert_eq!(system.events()[0].interaction, 1);
    }

    #[test]
    fn user_interfaces_have_actions_without_an_asset() {
        let mut system = InputSystem::default();
        system.start([]);
        system.update(0.01);
        hold(&mut system, &["DownArrow", "Return"]);
        let expected = Navigation {
            direction: [0.0, -1.0],
            submit: true,
            cancel: false,
        };
        assert_eq!(system.navigation(0), expected);
        hold(&mut system, &["DownArrow", "Return"]);
        assert!(!system.navigation(99).submit);
    }
}
