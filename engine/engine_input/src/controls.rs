use std::sync::{Arc, LazyLock};

use crate::keys;

/// What a control reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlKind {
    /// From 0 to 1. Uses one channel.
    Button,
    /// One number.
    Axis,
    /// Two numbers.
    Vector,
    /// Two numbers from -1 to 1. Small movements around the center are ignored.
    Stick,
}

impl ControlKind {
    fn channels(self) -> usize {
        match self {
            Self::Button | Self::Axis => 1,
            Self::Vector | Self::Stick => 2,
        }
    }

    pub fn is_vector(self) -> bool {
        self.channels() == 2
    }
}

/// A control of a device.
#[derive(Clone, Debug)]
pub struct Control {
    /// As in the paths of bindings, for example `buttonSouth`.
    pub name: String,
    /// For the user.
    pub label: String,
    pub kind: ControlKind,
    /// The first of the numbers of the device that belong to the control.
    pub channel: usize,
}

/// The controls of a kind of device.
#[derive(Debug)]
pub struct DeviceLayout {
    /// As in the paths of bindings, for example `Gamepad` in `<Gamepad>/buttonSouth`.
    pub name: &'static str,
    pub controls: Vec<Control>,
    pub channel_count: usize,
}

impl DeviceLayout {
    /// `controls` are names, labels and kinds. Channels are assigned in this order.
    pub fn new<N: Into<String>>(
        name: &'static str,
        controls: impl IntoIterator<Item = (N, N, ControlKind)>,
    ) -> Self {
        let mut channel_count = 0;
        let controls = controls
            .into_iter()
            .map(|(name, label, kind)| {
                let channel = channel_count;
                channel_count += kind.channels();
                Control {
                    name: name.into(),
                    label: label.into(),
                    kind,
                    channel,
                }
            })
            .collect();
        Self {
            name,
            controls,
            channel_count,
        }
    }

    pub fn control(&self, name: &str) -> Option<&Control> {
        let mut controls = self.controls.iter();
        controls.find(|control| control.name.eq_ignore_ascii_case(name))
    }

    /// The first channel of a control.
    pub fn channel(&self, name: &str) -> Option<usize> {
        self.control(name).map(|control| control.channel)
    }
}

/// The devices that the engine knows.
pub mod layouts {
    use super::*;

    /// The channel of a key is its number in `KeyCode`, minus one.
    pub fn keyboard() -> Arc<DeviceLayout> {
        static LAYOUT: LazyLock<Arc<DeviceLayout>> = LazyLock::new(|| {
            let keys = keys::keyboard_keys()
                .map(|(name, label)| (name, label, ControlKind::Button))
                .collect::<Vec<_>>();
            Arc::new(DeviceLayout::new("Keyboard", keys))
        });
        LAYOUT.clone()
    }

    pub fn mouse() -> Arc<DeviceLayout> {
        static LAYOUT: LazyLock<Arc<DeviceLayout>> = LazyLock::new(|| {
            Arc::new(DeviceLayout::new(
                "Mouse",
                [
                    ("leftButton", "Left Button", ControlKind::Button),
                    ("rightButton", "Right Button", ControlKind::Button),
                    ("middleButton", "Middle Button", ControlKind::Button),
                    ("position", "Position", ControlKind::Vector),
                    ("delta", "Delta", ControlKind::Vector),
                    ("scroll", "Scroll", ControlKind::Vector),
                ],
            ))
        });
        LAYOUT.clone()
    }

    /// Named like the controls of an Xbox controller, and by place where names differ.
    pub fn gamepad() -> Arc<DeviceLayout> {
        static LAYOUT: LazyLock<Arc<DeviceLayout>> = LazyLock::new(|| {
            use ControlKind::{Button, Stick};
            Arc::new(DeviceLayout::new(
                "Gamepad",
                [
                    ("buttonSouth", "A / Cross", Button),
                    ("buttonEast", "B / Circle", Button),
                    ("buttonWest", "X / Square", Button),
                    ("buttonNorth", "Y / Triangle", Button),
                    ("leftShoulder", "Left Shoulder", Button),
                    ("rightShoulder", "Right Shoulder", Button),
                    ("leftTrigger", "Left Trigger", Button),
                    ("rightTrigger", "Right Trigger", Button),
                    ("select", "Select", Button),
                    ("start", "Start", Button),
                    ("leftStickPress", "Left Stick Press", Button),
                    ("rightStickPress", "Right Stick Press", Button),
                    ("dpad", "D-Pad", Stick),
                    ("leftStick", "Left Stick", Stick),
                    ("rightStick", "Right Stick", Stick),
                ],
            ))
        });
        LAYOUT.clone()
    }

    pub fn all() -> [Arc<DeviceLayout>; 3] {
        [keyboard(), mouse(), gamepad()]
    }
}

/// How a binding reads one or two numbers of a device.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Reading {
    Single(usize),
    Vector(usize),
    Stick(usize),
    /// One axis of a vector, or only one direction of it if there is a sign.
    Part {
        channel: usize,
        is_stick: bool,
        axis: usize,
        sign: Option<f32>,
    },
    /// Any button of the device.
    Any,
}

impl Reading {
    /// `control` is the part of the path after the device.
    pub fn find(layout: &DeviceLayout, control: &str) -> Option<Self> {
        if control.eq_ignore_ascii_case("anyKey") && layout.name == "Keyboard" {
            return Some(Self::Any);
        }
        if let Some(control) = layout.control(control) {
            return Some(match control.kind {
                ControlKind::Button | ControlKind::Axis => Self::Single(control.channel),
                ControlKind::Vector => Self::Vector(control.channel),
                ControlKind::Stick => Self::Stick(control.channel),
            });
        }
        let (parent, part) = control.rsplit_once('/')?;
        let parent = layout.control(parent).filter(|c| c.kind.is_vector())?;
        let (_, axis, sign, _) = PARTS.iter().find(|(name, ..)| *name == part)?;
        Some(Self::Part {
            channel: parent.channel,
            is_stick: parent.kind == ControlKind::Stick,
            axis: *axis,
            sign: *sign,
        })
    }

    /// Numbers have 0 as the second value.
    pub fn value(self, channels: &[f32]) -> [f32; 2] {
        let vector = |channel: usize| [channels[channel], channels[channel + 1]];
        match self {
            Self::Single(channel) => [channels[channel], 0.0],
            Self::Vector(channel) => vector(channel),
            Self::Stick(channel) => dead_zone(vector(channel), DEAD_ZONE),
            Self::Part {
                channel,
                is_stick,
                axis,
                sign,
            } => {
                let mut value = vector(channel);
                if is_stick {
                    value = dead_zone(value, DEAD_ZONE);
                }
                let value = value[axis];
                [sign.map_or(value, |sign| (value * sign).max(0.0)), 0.0]
            }
            Self::Any => [channels.iter().copied().fold(0.0, f32::max), 0.0],
        }
    }
}

/// Parts of vectors: the name, the axis, the direction and the label.
pub(crate) const PARTS: [(&str, usize, Option<f32>, &str); 6] = [
    ("up", 1, Some(1.0), "Up"),
    ("down", 1, Some(-1.0), "Down"),
    ("left", 0, Some(-1.0), "Left"),
    ("right", 0, Some(1.0), "Right"),
    ("x", 0, None, "X"),
    ("y", 1, None, "Y"),
];

/// Sticks never rest exactly in the center, and do not quite reach the edge.
pub(crate) const DEAD_ZONE: [f32; 2] = [0.125, 0.925];

/// Lengths below the first limit become 0, those above the second one 1.
pub(crate) fn dead_zone([x, y]: [f32; 2], [min, max]: [f32; 2]) -> [f32; 2] {
    let length = x.hypot(y);
    if length <= min {
        return [0.0; 2];
    }
    let scale = ((length - min) / (max - min).max(1e-6)).min(1.0) / length;
    [x * scale, y * scale]
}

/// Splits `<Gamepad>/leftStick/up` into the device and the control.
pub fn split_path(path: &str) -> Option<(&str, &str)> {
    path.strip_prefix('<')?.split_once(">/")
}

/// The text that the user sees for the path of a control, for example `Left Stick Up`.
/// With `with_device`, the device is added.
pub fn display_name(path: &str, with_device: bool) -> String {
    let Some((device, control)) = split_path(path) else {
        return path.to_owned();
    };
    let layouts = layouts::all();
    let layout = layouts.iter().find(|layout| layout.name == device);
    let label = layout.and_then(|layout| {
        if let Some(control) = layout.control(control) {
            return Some(control.label.clone());
        }
        let (parent, part) = control.rsplit_once('/')?;
        let part = PARTS.iter().find(|(name, ..)| *name == part)?.3;
        Some(format!("{} {part}", layout.control(parent)?.label))
    });
    let label = match label {
        Some(label) => label,
        None if control == "anyKey" => "Any Key".to_owned(),
        None => control.to_owned(),
    };
    if with_device {
        format!("{label} [{device}]")
    } else {
        label
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_find_controls() {
        let gamepad = layouts::gamepad();
        let mut values = vec![0.0; gamepad.channel_count];
        let stick = gamepad.channel("leftStick").unwrap();
        values[stick] = -1.0;
        values[stick + 1] = 0.05;
        let read = |path| Reading::find(&gamepad, path).map(|reading| reading.value(&values));
        assert_eq!(read("leftStick/left").unwrap()[0].round(), 1.0);
        assert_eq!(read("leftStick/right"), Some([0.0, 0.0]));
        assert!(read("leftStick/x").unwrap()[0] < -0.99);
        assert_eq!(read("dpad"), Some([0.0, 0.0]));
        assert_eq!(read("leftStick/sideways"), None);
        assert_eq!(read("buttonSouth/x"), None);
        assert_eq!(split_path("<Mouse>/scroll/y"), Some(("Mouse", "scroll/y")));
        assert_eq!(
            display_name("<Gamepad>/leftStick/up", false),
            "Left Stick Up"
        );
        assert_eq!(
            display_name("<Keyboard>/leftCtrl", true),
            "Left Ctrl [Keyboard]"
        );
    }

    #[test]
    fn dead_zones_keep_the_direction() {
        assert_eq!(dead_zone([0.1, 0.0], DEAD_ZONE), [0.0, 0.0]);
        let [x, y] = dead_zone([0.8, 0.8], DEAD_ZONE);
        assert!((x - y).abs() < 1e-6 && (x.hypot(y) - 1.0).abs() < 1e-6);
    }
}
