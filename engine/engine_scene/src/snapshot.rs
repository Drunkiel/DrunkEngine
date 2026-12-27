use std::{collections::BTreeMap, path::Path};

use engine_project::{ProjectError, read_json, write_json};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{ObjectId, ScriptData};

/// 2 added scripts.
const FORMAT_VERSION: u32 = 2;

/// A copy of the contents of a scene. Also the format of scene files.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SceneSnapshot {
    format_version: u32,
    /// Parents come before their children, and siblings in their order.
    pub(crate) objects: Vec<ObjectData>,
}

impl SceneSnapshot {
    pub(crate) fn new(objects: Vec<ObjectData>) -> Self {
        Self {
            format_version: FORMAT_VERSION,
            objects,
        }
    }

    pub fn read(path: &Path) -> Result<Self, ProjectError> {
        /// Read first, because other fields may differ between versions.
        #[derive(Deserialize)]
        struct Header {
            format_version: u32,
        }
        let missing = || ProjectError::Io {
            path: path.to_owned(),
            source: std::io::ErrorKind::NotFound.into(),
        };
        let header: Header = read_json(path)?.ok_or_else(missing)?;
        if header.format_version > FORMAT_VERSION {
            return Err(ProjectError::UnsupportedVersion {
                found: header.format_version,
                supported: FORMAT_VERSION,
            });
        }
        read_json(path)?.ok_or_else(missing)
    }

    pub fn write(&self, path: &Path) -> Result<(), ProjectError> {
        write_json(path, self)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObjectData {
    pub(crate) id: ObjectId,
    pub(crate) name: String,
    #[serde(default = "active_by_default")]
    pub(crate) active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) parent: Option<ObjectId>,
    /// By the id of the component.
    #[serde(default)]
    pub(crate) components: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) scripts: Vec<ScriptData>,
}

fn active_by_default() -> bool {
    true
}
