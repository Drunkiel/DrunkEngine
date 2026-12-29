//! Reads gamepads with `gilrs`. The only code that knows it.

use std::collections::HashMap;

use gilrs::{Axis, Button, EventType, GamepadId, Gilrs, GilrsBuilder};

use crate::{
    controls::layouts,
    devices::{DeviceId, Devices},
};

const BUTTONS: [(Button, &str); 12] = [
    (Button::South, "buttonSouth"),
    (Button::East, "buttonEast"),
    (Button::West, "buttonWest"),
    (Button::North, "buttonNorth"),
    (Button::LeftTrigger, "leftShoulder"),
    (Button::RightTrigger, "rightShoulder"),
    (Button::LeftTrigger2, "leftTrigger"),
    (Button::RightTrigger2, "rightTrigger"),
    (Button::Select, "select"),
    (Button::Start, "start"),
    (Button::LeftThumb, "leftStickPress"),
    (Button::RightThumb, "rightStickPress"),
];

/// Axes with the control and whether they are its Y axis.
const AXES: [(Axis, &str, usize); 4] = [
    (Axis::LeftStickX, "leftStick", 0),
    (Axis::LeftStickY, "leftStick", 1),
    (Axis::RightStickX, "rightStick", 0),
    (Axis::RightStickY, "rightStick", 1),
];

/// Finds connected gamepads and reads them.
#[derive(Default)]
pub struct Gamepads {
    reader: Reader,
    ids: HashMap<GamepadId, DeviceId>,
}

/// Opened only when it is needed for the first time.
#[derive(Default)]
enum Reader {
    #[default]
    Closed,
    Open(Box<Gilrs>),
    Failed,
}

impl Gamepads {
    /// Adds and removes devices, and sets their values. Without `is_used` nothing is
    /// pressed.
    pub(crate) fn poll(&mut self, devices: &mut Devices, is_used: bool) {
        if matches!(self.reader, Reader::Closed) {
            self.reader = open();
        }
        let Reader::Open(gilrs) = &mut self.reader else {
            return;
        };
        let connected: Vec<_> = gilrs.gamepads().map(|(id, _)| id).collect();
        for id in connected {
            connect(gilrs, id, &mut self.ids, devices);
        }
        let layout = layouts::gamepad();
        while let Some(event) = gilrs.next_event() {
            match event.event {
                EventType::Connected => connect(gilrs, event.id, &mut self.ids, devices),
                EventType::Disconnected => {
                    if let Some(id) = self.ids.remove(&event.id) {
                        devices.remove(id);
                        log::info!("a gamepad was disconnected");
                    }
                }
                // Every change, so that short presses count.
                EventType::ButtonChanged(button, value, _) if is_used => {
                    let name = BUTTONS.iter().find(|(own, _)| *own == button);
                    if let Some((_, name)) = name
                        && let Some(id) = self.ids.get(&event.id)
                        && let Some(channel) = layout.channel(name)
                    {
                        devices.set(*id, channel, value);
                    }
                }
                _ => {}
            }
        }
        if !is_used {
            return;
        }
        for (gamepad, id) in &self.ids {
            let Some(gamepad) = gilrs.connected_gamepad(*gamepad) else {
                continue;
            };
            for (button, name) in BUTTONS {
                if let Some(channel) = layout.channel(name) {
                    let data = gamepad.button_data(button);
                    let value = data.map_or(0.0, |data| data.value());
                    devices.set(*id, channel, value);
                }
            }
            for (axis, name, offset) in AXES {
                if let Some(channel) = layout.channel(name) {
                    devices.set(*id, channel + offset, gamepad.value(axis));
                }
            }
            if let Some(channel) = layout.channel("dpad") {
                let pressed = |button| f32::from(u8::from(gamepad.is_pressed(button)));
                // Some gamepads report it as buttons, others as axes.
                let x = pressed(Button::DPadRight) - pressed(Button::DPadLeft)
                    + gamepad.value(Axis::DPadX);
                let y = pressed(Button::DPadUp) - pressed(Button::DPadDown)
                    + gamepad.value(Axis::DPadY);
                devices.set(*id, channel, x.clamp(-1.0, 1.0));
                devices.set(*id, channel + 1, y.clamp(-1.0, 1.0));
            }
        }
    }
}

fn open() -> Reader {
    // The dead zones are those of the controls.
    let builder = GilrsBuilder::new().with_default_filters(false);
    match builder.build() {
        Ok(gilrs) => Reader::Open(Box::new(gilrs)),
        Err(error) => {
            log::warn!("gamepads cannot be used: {error}");
            Reader::Failed
        }
    }
}

fn connect(
    gilrs: &Gilrs,
    id: GamepadId,
    ids: &mut HashMap<GamepadId, DeviceId>,
    devices: &mut Devices,
) {
    ids.entry(id).or_insert_with(|| {
        let name = gilrs.gamepad(id).name().to_owned();
        log::info!("the gamepad `{name}` was connected");
        devices.add(layouts::gamepad(), name)
    });
}
