//! Reads gamepads with `gilrs`. The only code that knows it.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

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

/// After a gap this long, for example because no game was running, all gamepads are looked for
/// again.
const MAX_GAP: Duration = Duration::from_secs(1);
/// How long to wait after a gamepad came or went before looking for all of them again. Several
/// changes often follow each other.
const SETTLE_TIME: Duration = Duration::from_secs(1);

/// Finds connected gamepads and reads them.
///
/// `gilrs` reports only the first of several changes that happen between two calls, and keeps
/// the others until the next change. A gamepad that went away and came back while no game was
/// running would stay lost. Therefore it is opened again after a gap and after changes.
#[derive(Default)]
pub struct Gamepads {
    reader: Reader,
    ids: HashMap<GamepadId, DeviceId>,
    last_poll: Option<Instant>,
    /// When to look for all gamepads again.
    search_at: Option<Instant>,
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
        self.search(devices, Instant::now());
        let Reader::Open(gilrs) = &mut self.reader else {
            return;
        };
        let layout = layouts::gamepad();
        while let Some(event) = gilrs.next_event() {
            match event.event {
                EventType::Connected => {
                    self.search_at = Some(Instant::now() + SETTLE_TIME);
                    let gamepad = gilrs.gamepad(event.id);
                    let ids = &mut self.ids;
                    ids.entry(event.id)
                        .or_insert_with(|| add(devices, gamepad.name()));
                }
                EventType::Disconnected => {
                    self.search_at = Some(Instant::now() + SETTLE_TIME);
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

impl Gamepads {
    /// Opens the reader if it is closed or may have missed something.
    fn search(&mut self, devices: &mut Devices, now: Instant) {
        let last = self.last_poll.replace(now);
        let is_due = match self.reader {
            Reader::Failed => return,
            Reader::Closed => true,
            Reader::Open(_) => {
                last.is_none_or(|last| now.duration_since(last) > MAX_GAP)
                    || self.search_at.is_some_and(|time| time <= now)
            }
        };
        if !is_due {
            return;
        }
        self.search_at = None;
        self.reader = open();
        let found: Vec<_> = match &self.reader {
            Reader::Open(gilrs) => gilrs
                .gamepads()
                .map(|(id, gamepad)| (id, gamepad.name().to_owned()))
                .collect(),
            _ => Vec::new(),
        };
        self.ids = match_devices(self.ids.values().copied().collect(), found, devices);
    }
}

/// Gives gamepads that were there before the same devices, removes the devices of those that
/// are missing, and adds new ones.
fn match_devices<T: std::hash::Hash + Eq>(
    mut old: Vec<DeviceId>,
    found: Vec<(T, String)>,
    devices: &mut Devices,
) -> HashMap<T, DeviceId> {
    old.sort_by_key(|id| id.0);
    let mut kept = HashMap::new();
    let mut new = Vec::new();
    for (gamepad, name) in found {
        let same = |id: &DeviceId| devices.get(*id).is_some_and(|device| device.name == name);
        match old.iter().position(same) {
            Some(index) => {
                kept.insert(gamepad, old.remove(index));
            }
            None => new.push((gamepad, name)),
        }
    }
    for id in old {
        devices.remove(id);
        log::info!("a gamepad was disconnected");
    }
    for (gamepad, name) in new {
        kept.insert(gamepad, add(devices, &name));
    }
    kept
}

fn open() -> Reader {
    // The dead zones are those of the controls. Rumble is not used, and its thread would
    // write to gamepads that are not there any more until somebody reads the next event.
    let builder = GilrsBuilder::new()
        .with_default_filters(false)
        .with_force_feedback(false);
    match builder.build() {
        Ok(gilrs) => Reader::Open(Box::new(gilrs)),
        Err(error) => {
            log::warn!("gamepads cannot be used: {error}");
            Reader::Failed
        }
    }
}

fn add(devices: &mut Devices, name: &str) -> DeviceId {
    log::info!("the gamepad `{name}` was connected");
    devices.add(layouts::gamepad(), name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gamepads_that_come_back_keep_their_device() {
        let mut devices = Devices::default();
        let count = devices.iter().count();
        let found = |names: &[&str]| -> Vec<(usize, String)> {
            let names = names.iter().map(|name| (*name).to_owned());
            names.enumerate().collect()
        };
        let first = match_devices(Vec::new(), found(&["A", "B", "B"]), &mut devices);
        assert_eq!(devices.iter().count(), count + 3);
        let ids = |map: &HashMap<usize, DeviceId>| map.values().copied().collect::<Vec<_>>();

        // Others can have the numbers now.
        let version = devices.version;
        let second = match_devices(ids(&first), found(&["B", "A", "B"]), &mut devices);
        assert_eq!(second[&1], first[&0]);
        assert_eq!((second[&0], second[&2]), (first[&1], first[&2]));
        assert_eq!(devices.version, version);

        let third = match_devices(ids(&second), found(&["B", "C"]), &mut devices);
        assert_eq!(third[&0], first[&1]);
        assert!(devices.get(first[&0]).is_none() && devices.get(first[&2]).is_none());
        assert_eq!(devices.get(third[&1]).unwrap().name, "C");
        assert_eq!(devices.iter().count(), count + 2);
    }
}
