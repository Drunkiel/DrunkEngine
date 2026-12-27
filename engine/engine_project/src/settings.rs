use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{ProjectError, files};

/// A group of settings stored in one file of the project.
///
/// Add `#[serde(default)]` to the type. Files saved before a field existed can
/// then still be read.
pub trait SettingsSection: Serialize + DeserializeOwned + Default {
    /// Unique and stable; becomes the file name. Plugins should add a prefix,
    /// e.g. `"my_plugin.graph"`.
    const ID: &'static str;
}

/// The settings of a project, loaded from disk when first used.
#[derive(Debug)]
pub struct ProjectSettings {
    folder: PathBuf,
    loaded: BTreeMap<&'static str, Value>,
    unsaved: BTreeSet<&'static str>,
}

impl ProjectSettings {
    pub(crate) fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            loaded: BTreeMap::new(),
            unsaved: BTreeSet::new(),
        }
    }

    /// Returns the current values, or the defaults if they were never saved.
    pub fn get<T: SettingsSection>(&mut self) -> Result<T, ProjectError> {
        let path = self.path::<T>();
        let invalid = |source| ProjectError::Json {
            path: path.clone(),
            source,
        };
        let value = match self.loaded.get(T::ID) {
            Some(value) => value,
            None => {
                let value = match files::read_json(&path)? {
                    Some(value) => value,
                    None => serde_json::to_value(T::default()).map_err(invalid)?,
                };
                // Check now, so that invalid files are not kept.
                T::deserialize(&value).map_err(invalid)?;
                self.loaded.entry(T::ID).or_insert(value)
            }
        };
        T::deserialize(value).map_err(invalid)
    }

    /// Changes the values in memory. Returns whether they were different.
    /// They are written by the next [`save`](Self::save).
    pub fn set<T: SettingsSection>(&mut self, section: &T) -> Result<bool, ProjectError> {
        let value = serde_json::to_value(section).map_err(|source| ProjectError::Json {
            path: self.path::<T>(),
            source,
        })?;
        if self.loaded.get(T::ID) == Some(&value) {
            return Ok(false);
        }
        self.loaded.insert(T::ID, value);
        self.unsaved.insert(T::ID);
        Ok(true)
    }

    pub fn has_unsaved_changes(&self) -> bool {
        !self.unsaved.is_empty()
    }

    /// Writes the changed sections. Sections that fail stay unsaved, and the
    /// first error is returned.
    pub fn save(&mut self) -> Result<(), ProjectError> {
        let mut result = Ok(());
        let (folder, loaded) = (&self.folder, &self.loaded);
        self.unsaved.retain(|id| {
            let Some(value) = loaded.get(id) else {
                return false;
            };
            match files::write_json(&folder.join(format!("{id}.json")), value) {
                Ok(()) => false,
                Err(error) => {
                    if result.is_ok() {
                        result = Err(error);
                    }
                    true
                }
            }
        });
        result
    }

    fn path<T: SettingsSection>(&self) -> PathBuf {
        self.folder.join(format!("{}.json", T::ID))
    }
}
