use engine_physics::Messages;
use engine_scene::{ObjectId, Scene};
use serde::Deserialize;
use serde_json::Value;

/// A class of scripts that can be added to objects.
#[derive(Clone, Debug, Deserialize)]
pub struct ScriptClass {
    /// Includes the namespace.
    pub name: String,
    pub fields: Vec<ScriptField>,
    /// Ids of components and names of classes that have to be added too.
    pub requires: Vec<String>,
    /// Bits for the kinds of [`Messages`] that the class receives from physics.
    messages: u32,
    /// Whether the class has OnAnimatorMove.
    #[serde(default)]
    pub animator_move: bool,
    /// Whether the class has OnAnimatorIK.
    #[serde(default)]
    pub animator_ik: bool,
    /// Those that buttons and other controls can call.
    pub methods: Vec<ScriptMethod>,
}

/// A public method with at most one parameter.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ScriptMethod {
    pub name: String,
    pub parameter: MethodParameter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MethodParameter {
    None,
    Bool,
    Integer,
    Number,
    Text,
}

impl ScriptClass {
    pub fn messages(&self) -> Messages {
        Messages::from_bits(self.messages)
    }
}

/// The type of a field, as far as the Inspector is concerned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Bool,
    Integer,
    Number,
    Text,
    Vector2,
    Vector3,
    Color,
    /// One bit for every layer.
    LayerMask,
    Enum,
    /// A game object or one of its components.
    Object,
    Sprite,
    Font,
    Material,
    Mesh,
    Texture,
    Model,
    Prefab,
    /// A file with an animator controller.
    Controller,
    /// A file with a sound.
    AudioClip,
    /// A file with input actions.
    InputActions,
    /// One of the actions in such a file.
    InputAction,
}

/// A field that is shown in the Inspector and saved with the scene.
#[derive(Clone, Debug, Deserialize)]
pub struct ScriptField {
    pub name: String,
    pub kind: FieldKind,
    /// The value in the code.
    pub default: Value,
    pub header: Option<String>,
    pub tooltip: Option<String>,
    pub range: Option<[f64; 2]>,
    /// The names of the values of an enum.
    #[serde(default)]
    pub options: Vec<String>,
    /// For objects, the name of the expected class.
    #[serde(default)]
    pub type_name: String,
    /// Ids of components, one of which an object must have.
    components: Option<Vec<String>>,
    /// Classes of scripts, one of which an object must have.
    scripts: Option<Vec<String>>,
}

impl ScriptField {
    /// Whether the field can refer to this object.
    pub fn accepts(&self, scene: &Scene, id: ObjectId) -> bool {
        self.components.as_ref().is_none_or(|components| {
            components
                .iter()
                .any(|component| scene.has_component(id, component))
        }) && self.scripts.as_ref().is_none_or(|classes| {
            scene
                .scripts(id)
                .iter()
                .any(|script| classes.contains(&script.class))
        })
    }
}
