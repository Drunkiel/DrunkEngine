//! Presets: the values of a component, to be used for others of its kind.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::AssetId;

/// The target of presets for the import settings of images.
pub const IMPORT_TEXTURE: &str = "import:texture";
/// The target of presets for the import settings of models.
pub const IMPORT_MODEL: &str = "import:model";

/// The contents of a `.preset` file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PresetData {
    /// What the values are for: the id of a component, `script:` with the name of a class,
    /// [`IMPORT_TEXTURE`] or [`IMPORT_MODEL`].
    pub target: String,
    /// As in a scene file, without references to objects.
    pub values: Value,
}

#[derive(Clone, Debug)]
pub struct PresetAsset {
    pub id: AssetId,
    /// That of the file, without its extension.
    pub name: String,
    pub path: PathBuf,
    pub data: PresetData,
}
