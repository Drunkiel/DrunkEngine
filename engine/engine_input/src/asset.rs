use std::hash::{BuildHasher, RandomState};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// Actions and the controls that trigger them, as in an `.inputactions` file.
///
/// Everything that the engine does not know is kept, so that files from Unity do not lose
/// anything.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ActionAsset {
    pub name: String,
    pub maps: Vec<ActionMap>,
    pub control_schemes: Vec<ControlScheme>,
    /// What the engine does not know.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// Actions that belong together, for example those for driving a car.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ActionMap {
    pub name: String,
    pub id: String,
    pub actions: Vec<Action>,
    /// The bindings of all actions. The parts of a composite follow it.
    pub bindings: Vec<Binding>,
    /// What the engine does not know.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActionKind {
    /// Reports every change of the strongest control.
    Value,
    /// Is performed once when a control is pressed.
    #[default]
    Button,
    /// Reports every change of every control.
    PassThrough,
}

/// Something that the player can do.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Action {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: ActionKind,
    pub id: String,
    /// `Vector2`, `Axis` or `Button`.
    pub expected_control_type: String,
    /// For example `Invert;Scale(factor=2)`.
    pub processors: String,
    /// For example `Hold(duration=0.4)`.
    pub interactions: String,
    /// What the engine does not know.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// Connects a control with an action, or combines several controls.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Binding {
    /// The name of a composite, or which part of one this is.
    pub name: String,
    pub id: String,
    /// `<Gamepad>/leftStick`, or `2DVector` for a composite.
    pub path: String,
    pub interactions: String,
    pub processors: String,
    /// The control schemes that the binding belongs to, separated by `;`.
    pub groups: String,
    /// The name of the action.
    pub action: String,
    pub is_composite: bool,
    pub is_part_of_composite: bool,
    /// What the engine does not know.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// Devices that are used together, for example a keyboard with a mouse.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ControlScheme {
    pub name: String,
    /// What bindings have in their groups.
    pub binding_group: String,
    pub devices: Vec<SchemeDevice>,
    /// What the engine does not know.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SchemeDevice {
    /// For example `<Gamepad>`.
    pub device_path: String,
    pub is_optional: bool,
    #[serde(rename = "isOR")]
    pub is_or: bool,
    /// What the engine does not know.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// Combines several controls to one value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompositeKind {
    /// Two controls for an axis, such as W and S.
    Axis,
    /// Four controls for a direction, such as WASD.
    Vector,
    /// A control that counts only while another one is held.
    OneModifier,
    TwoModifiers,
}

impl CompositeKind {
    pub const ALL: [Self; 4] = [
        Self::Vector,
        Self::Axis,
        Self::OneModifier,
        Self::TwoModifiers,
    ];

    /// The name in the path of the binding.
    pub fn path(self) -> &'static str {
        match self {
            Self::Axis => "1DAxis",
            Self::Vector => "2DVector",
            Self::OneModifier => "OneModifier",
            Self::TwoModifiers => "TwoModifiers",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Axis => "Positive\\Negative",
            Self::Vector => "Up\\Down\\Left\\Right",
            Self::OneModifier => "One Modifier",
            Self::TwoModifiers => "Two Modifiers",
        }
    }

    pub fn parts(self) -> &'static [&'static str] {
        match self {
            Self::Axis => &["negative", "positive"],
            Self::Vector => &["up", "down", "left", "right"],
            Self::OneModifier => &["modifier", "binding"],
            Self::TwoModifiers => &["modifier1", "modifier2", "binding"],
        }
    }

    /// Also knows the other names that Unity uses.
    pub fn from_path(path: &str) -> Option<Self> {
        let name = path.split('(').next().unwrap_or_default();
        Some(match name {
            "1DAxis" | "Axis" => Self::Axis,
            "2DVector" | "Dpad" => Self::Vector,
            "OneModifier" | "ButtonWithOneModifier" => Self::OneModifier,
            "TwoModifiers" | "ButtonWithTwoModifiers" => Self::TwoModifiers,
            _ => return None,
        })
    }
}

impl ActionAsset {
    pub fn parse(text: &str) -> Result<Self, String> {
        // Some editors write a mark for the encoding at the start of files.
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
    }

    pub fn to_text(&self) -> String {
        // These types cannot fail to be written.
        serde_json::to_string_pretty(self).unwrap_or_default() + "\n"
    }

    pub fn map(&self, name: &str) -> Option<&ActionMap> {
        self.maps.iter().find(|map| map.name == name)
    }

    /// Actions that most games need, for a new file. The engine also uses its map `UI` for
    /// user interfaces that have no actions of their own.
    pub fn template(name: &str) -> Self {
        const KEYS: &str = "Keyboard&Mouse";
        const PAD: &str = "Gamepad";
        let mut player = ActionMap::new("Player");
        player.add_action("Move", ActionKind::Value, "Vector2");
        let wasd = ["w", "s", "a", "d"];
        let arrows = ["upArrow", "downArrow", "leftArrow", "rightArrow"];
        player.add_vector("Move", "WASD", wasd, KEYS);
        player.add_vector("Move", "Arrows", arrows, KEYS);
        player.add_binding("Move", "<Gamepad>/leftStick", PAD);
        player.add_action("Look", ActionKind::Value, "Vector2");
        player.add_binding("Look", "<Mouse>/delta", KEYS);
        player.add_binding("Look", "<Gamepad>/rightStick", PAD);
        for (action, key, button) in [
            ("Jump", "<Keyboard>/space", "<Gamepad>/buttonSouth"),
            ("Fire", "<Mouse>/leftButton", "<Gamepad>/rightTrigger"),
            ("Interact", "<Keyboard>/e", "<Gamepad>/buttonNorth"),
        ] {
            player.add_action(action, ActionKind::Button, "Button");
            player.add_binding(action, key, KEYS);
            player.add_binding(action, button, PAD);
        }
        let mut ui = ActionMap::new("UI");
        ui.add_action("Navigate", ActionKind::PassThrough, "Vector2");
        ui.add_vector("Navigate", "Arrows", arrows, KEYS);
        ui.add_vector("Navigate", "WASD", wasd, KEYS);
        ui.add_binding("Navigate", "<Gamepad>/dpad", PAD);
        ui.add_binding("Navigate", "<Gamepad>/leftStick", PAD);
        ui.add_action("Submit", ActionKind::Button, "Button");
        ui.add_binding("Submit", "<Keyboard>/enter", KEYS);
        ui.add_binding("Submit", "<Gamepad>/buttonSouth", PAD);
        ui.add_action("Cancel", ActionKind::Button, "Button");
        ui.add_binding("Cancel", "<Keyboard>/escape", KEYS);
        ui.add_binding("Cancel", "<Gamepad>/buttonEast", PAD);
        let scheme = |name: &str, devices: &[&str]| ControlScheme {
            name: name.to_owned(),
            binding_group: name.to_owned(),
            devices: devices
                .iter()
                .map(|device| SchemeDevice {
                    device_path: format!("<{device}>"),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        Self {
            name: name.to_owned(),
            maps: vec![player, ui],
            control_schemes: vec![
                scheme(KEYS, &["Keyboard", "Mouse"]),
                scheme(PAD, &["Gamepad"]),
            ],
            ..Default::default()
        }
    }
}

impl ActionMap {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            id: new_guid(),
            ..Default::default()
        }
    }

    pub fn action(&self, name: &str) -> Option<&Action> {
        self.actions.iter().find(|action| action.name == name)
    }

    pub fn add_action(&mut self, name: &str, kind: ActionKind, control_type: &str) {
        self.actions.push(Action {
            name: name.to_owned(),
            kind,
            id: new_guid(),
            expected_control_type: control_type.to_owned(),
            // As Unity writes it: actions with a value start with that of controls that are
            // used already.
            other: Map::from_iter([(
                "initialStateCheck".to_owned(),
                json!(kind == ActionKind::Value),
            )]),
            ..Default::default()
        });
    }

    pub fn add_binding(&mut self, action: &str, path: &str, groups: &str) {
        self.bindings.push(Binding::new(action, path, groups));
    }

    /// Adds a composite with parts that have no control yet.
    pub fn add_composite(&mut self, action: &str, kind: CompositeKind) {
        self.bindings.push(Binding {
            name: kind.label().to_owned(),
            is_composite: true,
            ..Binding::new(action, kind.path(), "")
        });
        for part in kind.parts() {
            self.bindings.push(Binding {
                name: (*part).to_owned(),
                is_part_of_composite: true,
                ..Binding::new(action, "", "")
            });
        }
    }

    fn add_vector(&mut self, action: &str, name: &str, keys: [&str; 4], groups: &str) {
        self.bindings.push(Binding {
            name: name.to_owned(),
            is_composite: true,
            ..Binding::new(action, CompositeKind::Vector.path(), "")
        });
        for (part, key) in CompositeKind::Vector.parts().iter().zip(keys) {
            self.bindings.push(Binding {
                name: (*part).to_owned(),
                is_part_of_composite: true,
                ..Binding::new(action, &format!("<Keyboard>/{key}"), groups)
            });
        }
    }

    /// The indices of a binding and, if it is a composite, of its parts.
    pub fn with_parts(&self, index: usize) -> std::ops::Range<usize> {
        let mut end = index + 1;
        if self.bindings.get(index).is_some_and(|b| b.is_composite) {
            while self
                .bindings
                .get(end)
                .is_some_and(|binding| binding.is_part_of_composite)
            {
                end += 1;
            }
        }
        index..end
    }
}

impl Binding {
    pub fn new(action: &str, path: &str, groups: &str) -> Self {
        Self {
            id: new_guid(),
            path: path.to_owned(),
            groups: groups.to_owned(),
            action: action.to_owned(),
            ..Default::default()
        }
    }

    pub fn has_group(&self, group: &str) -> bool {
        self.groups.split(';').any(|own| own.trim() == group)
    }

    pub fn set_group(&mut self, group: &str, is_member: bool) {
        let mut groups: Vec<_> = self.groups.split(';').map(str::trim).collect();
        groups.retain(|own| !own.is_empty() && *own != group);
        if is_member {
            groups.push(group);
        }
        self.groups = groups.join(";");
    }
}

/// A random id, written as Unity does.
pub fn new_guid() -> String {
    // Every `RandomState` is different.
    let [a, b] = [0, 1].map(|part: u8| RandomState::new().hash_one(part));
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        a >> 32,
        (a >> 16) & 0xffff,
        a & 0xfff,
        0x8000 | ((b >> 48) & 0x3fff),
        b & 0xffff_ffff_ffff
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_from_unity_are_kept() {
        let text = r#"{
            "name": "Controls",
            "maps": [{
                "name": "Car", "id": "a",
                "actions": [{"name": "Steer", "type": "Value", "id": "b",
                    "expectedControlType": "Axis", "processors": "", "interactions": "",
                    "initialStateCheck": true}],
                "bindings": [{"name": "", "id": "c", "path": "<Gamepad>/leftStick/x",
                    "interactions": "", "processors": "Invert", "groups": ";Gamepad",
                    "action": "Steer", "isComposite": false, "isPartOfComposite": false}]
            }],
            "controlSchemes": [{"name": "Gamepad", "bindingGroup": "Gamepad", "devices":
                [{"devicePath": "<Gamepad>", "isOptional": false, "isOR": false}]}],
            "version": 1
        }"#;
        let asset = ActionAsset::parse(text).unwrap();
        assert!(asset.maps[0].bindings[0].has_group("Gamepad"));
        let (before, after): (Value, Value) = (
            serde_json::from_str(text).unwrap(),
            serde_json::from_str(&asset.to_text()).unwrap(),
        );
        assert_eq!(before, after);
    }

    #[test]
    fn composites_have_parts() {
        let mut map = ActionMap::new("Player");
        map.add_binding("Move", "<Gamepad>/leftStick", "");
        map.add_composite("Move", CompositeKind::Vector);
        map.add_binding("Fire", "<Mouse>/leftButton", "");
        assert_eq!(map.with_parts(0), 0..1);
        assert_eq!(map.with_parts(1), 1..6);
        let mut binding = Binding::new("Fire", "", "A;B");
        binding.set_group("A", false);
        binding.set_group("C", true);
        assert_eq!(binding.groups, "B;C");
        assert_ne!(new_guid(), new_guid());
        assert_eq!(new_guid().len(), 36);
    }
}
