use std::{
    collections::BTreeMap,
    env,
    path::{Path, PathBuf},
};

use engine_project::{ProjectError, read_json, write_json};
use serde::{Deserialize, Serialize};

const MAX_RECENT_PROJECTS: usize = 10;

/// Settings of the editor itself, shared by all projects of the user.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    /// Most recent first.
    pub recent_projects: Vec<PathBuf>,
    /// The scene that was open last in each recent project.
    pub last_scenes: BTreeMap<PathBuf, PathBuf>,
}

impl Preferences {
    /// Falls back to the defaults if the file is missing or invalid.
    pub fn load(path: &Path) -> Self {
        match read_json(path) {
            Ok(preferences) => preferences.unwrap_or_default(),
            Err(error) => {
                log::warn!("could not read the editor preferences: {error}");
                Self::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), ProjectError> {
        write_json(path, self)
    }

    pub fn add_recent(&mut self, project: &Path) {
        self.recent_projects.retain(|p| p != project);
        self.recent_projects.insert(0, project.to_owned());
        self.recent_projects.truncate(MAX_RECENT_PROJECTS);
        let recent = &self.recent_projects;
        self.last_scenes
            .retain(|project, _| recent.contains(project));
    }
}

/// Where the preferences are stored, following the conventions of the system.
/// `None` if the system does not say where that is.
pub(crate) fn default_path() -> Option<PathBuf> {
    let variable = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let folder = if cfg!(windows) {
        variable("APPDATA")?
    } else if cfg!(target_os = "macos") {
        variable("HOME")?.join("Library/Application Support")
    } else {
        variable("XDG_CONFIG_HOME").or_else(|| Some(variable("HOME")?.join(".config")))?
    };
    Some(folder.join("experimental-engine").join("editor.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_projects_are_unique_and_limited() {
        let mut preferences = Preferences::default();
        for i in 0..MAX_RECENT_PROJECTS + 2 {
            preferences.add_recent(Path::new(&format!("/{i}")));
        }
        assert_eq!(preferences.recent_projects.len(), MAX_RECENT_PROJECTS);

        preferences.add_recent(Path::new("/5"));
        assert_eq!(preferences.recent_projects[0], Path::new("/5"));
        assert_eq!(preferences.recent_projects.len(), MAX_RECENT_PROJECTS);
    }
}
