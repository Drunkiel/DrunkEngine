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
    Enum,
    /// A game object or one of its components.
    Object,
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
    /// The component that an object must have.
    component: Option<String>,
    /// Classes of scripts, one of which an object must have.
    scripts: Option<Vec<String>>,
}

impl ScriptField {
    /// Whether the field can refer to this object.
    pub fn accepts(&self, scene: &Scene, id: ObjectId) -> bool {
        self.component
            .as_ref()
            .is_none_or(|component| scene.has_component(id, component))
            && self.scripts.as_ref().is_none_or(|classes| {
                scene
                    .scripts(id)
                    .iter()
                    .any(|script| classes.contains(&script.class))
            })
    }
}
