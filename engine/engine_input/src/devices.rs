use std::sync::Arc;

use crate::controls::{ControlKind, DeviceLayout, Reading, layouts};

/// Buttons count as pressed from here. Triggers can be anywhere between 0 and 1.
pub(crate) const PRESS_POINT: f32 = 0.5;
/// Pressed buttons count as released below this, so that they do not flicker.
pub(crate) const RELEASE_POINT: f32 = 0.375;

/// Identifies a connected device. Never used again after it was removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DeviceId(pub(crate) u32);

/// The current values of a device.
#[derive(Clone, Debug)]
pub struct Device {
    pub id: DeviceId,
    pub layout: Arc<DeviceLayout>,
    /// For example the name of the manufacturer.
    pub name: String,
    values: Vec<f32>,
    /// The values of the update before.
    previous: Vec<f32>,
    /// Channels of buttons that were pressed since the last update, even if they were
    /// released again.
    pressed: Vec<bool>,
}

impl Device {
    pub fn values(&self) -> &[f32] {
        &self.values
    }

    /// The values of the update before.
    pub(crate) fn previous(&self) -> &[f32] {
        &self.previous
    }

    /// The channels that were pressed since the last update.
    pub fn was_pressed(&self, channel: usize) -> bool {
        self.pressed[channel]
    }

    pub(crate) fn was_released(&self, channel: usize) -> bool {
        self.values[channel] < PRESS_POINT
            && (self.pressed[channel] || self.previous[channel] >= PRESS_POINT)
    }

    /// Values in which buttons that were only pressed shortly are pressed. `None` if there
    /// are no such buttons.
    pub(crate) fn short_presses(&self) -> Option<Vec<f32>> {
        let is_short = |channel: usize| self.pressed[channel] && self.values[channel] < PRESS_POINT;
        (0..self.values.len()).any(is_short).then(|| {
            let mut values = self.values.clone();
            for (channel, value) in values.iter_mut().enumerate() {
                if is_short(channel) {
                    *value = 1.0;
                }
            }
            values
        })
    }

    fn is_used(&self) -> bool {
        self.layout.controls.iter().any(|control| {
            let changed = |channel: usize| {
                (self.values[channel] - self.previous[channel]).abs() > f32::EPSILON
            };
            match control.kind {
                // A stick that is not quite in the center does not count.
                ControlKind::Stick => {
                    let value = Reading::Stick(control.channel).value(&self.values);
                    value != [0.0; 2] && (changed(control.channel) || changed(control.channel + 1))
                }
                ControlKind::Vector => changed(control.channel) || changed(control.channel + 1),
                ControlKind::Button | ControlKind::Axis => {
                    self.pressed[control.channel]
                        || (self.values[control.channel] >= PRESS_POINT && changed(control.channel))
                }
            }
        })
    }
}

/// All connected devices. The keyboard and the mouse are always there.
#[derive(Debug)]
pub struct Devices {
    list: Vec<Device>,
    next_id: u32,
    /// Changes when devices are added or removed.
    pub(crate) version: u64,
    last_used: DeviceId,
}

impl Devices {
    pub const KEYBOARD: DeviceId = DeviceId(0);
    pub const MOUSE: DeviceId = DeviceId(1);

    pub fn add(&mut self, layout: Arc<DeviceLayout>, name: impl Into<String>) -> DeviceId {
        let id = DeviceId(self.next_id);
        self.next_id += 1;
        self.version += 1;
        let count = layout.channel_count;
        self.list.push(Device {
            id,
            layout,
            name: name.into(),
            values: vec![0.0; count],
            previous: vec![0.0; count],
            pressed: vec![false; count],
        });
        id
    }

    pub fn remove(&mut self, id: DeviceId) {
        self.list.retain(|device| device.id != id);
        self.version += 1;
        if self.last_used == id {
            self.last_used = Self::KEYBOARD;
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &Device> {
        self.list.iter()
    }

    pub fn get(&self, id: DeviceId) -> Option<&Device> {
        self.list.iter().find(|device| device.id == id)
    }

    /// The connected devices of a kind, for example `Gamepad`.
    pub fn of_kind<'a>(&'a self, layout: &'a str) -> impl Iterator<Item = &'a Device> {
        self.iter()
            .filter(move |device| device.layout.name == layout)
    }

    /// The device that the player used last.
    pub fn last_used(&self) -> Option<&Device> {
        self.get(self.last_used)
    }

    /// Sets a number of a device. Buttons are remembered as pressed until the next update.
    pub fn set(&mut self, id: DeviceId, channel: usize, value: f32) {
        let Some(device) = self.list.iter_mut().find(|device| device.id == id) else {
            return;
        };
        if let Some(old) = device.values.get_mut(channel) {
            if *old < PRESS_POINT && value >= PRESS_POINT {
                device.pressed[channel] = true;
            }
            *old = value;
        }
    }

    /// For buttons that were pressed and released before `set` was called.
    pub fn press(&mut self, id: DeviceId, channel: usize) {
        let device = self.list.iter_mut().find(|device| device.id == id);
        if let Some(pressed) = device.and_then(|device| device.pressed.get_mut(channel)) {
            *pressed = true;
        }
    }

    pub fn release_all(&mut self) {
        for device in &mut self.list {
            device.values.fill(0.0);
            device.pressed.fill(false);
        }
    }

    pub(crate) fn find_last_used(&mut self) {
        if let Some(device) = self.list.iter().find(|device| device.is_used()) {
            self.last_used = device.id;
        }
    }

    /// Call when everything has seen the current values.
    pub(crate) fn finish_update(&mut self) {
        for device in &mut self.list {
            device.previous.copy_from_slice(&device.values);
            device.pressed.fill(false);
        }
    }

    /// Paths of the controls that were pressed or moved far since the last update, for
    /// choosing a new binding.
    pub fn newly_used(&self) -> Vec<String> {
        let mut paths = Vec::new();
        for device in &self.list {
            let layout = device.layout.name;
            for control in &device.layout.controls {
                let name = &control.name;
                match control.kind {
                    ControlKind::Button if device.pressed[control.channel] => {
                        paths.push(format!("<{layout}>/{name}"));
                    }
                    // The mouse always moves a little.
                    ControlKind::Stick | ControlKind::Vector
                        if name != "position" && name != "delta" =>
                    {
                        let read = |values| Reading::Stick(control.channel).value(values);
                        let (now, before) = (read(&device.values), read(&device.previous));
                        let is_far = |[x, y]: [f32; 2]| x.hypot(y) >= PRESS_POINT;
                        if is_far(now) && !is_far(before) {
                            let part = match now {
                                [x, y] if x.abs() > y.abs() => {
                                    if x > 0.0 {
                                        "right"
                                    } else {
                                        "left"
                                    }
                                }
                                [_, y] => {
                                    if y > 0.0 {
                                        "up"
                                    } else {
                                        "down"
                                    }
                                }
                            };
                            paths.push(format!("<{layout}>/{name}/{part}"));
                        }
                    }
                    _ => {}
                }
            }
        }
        paths
    }
}

impl Default for Devices {
    fn default() -> Self {
        let mut devices = Self {
            list: Vec::new(),
            next_id: 0,
            version: 0,
            last_used: Self::KEYBOARD,
        };
        devices.add(layouts::keyboard(), "Keyboard");
        devices.add(layouts::mouse(), "Mouse");
        devices
    }
}
