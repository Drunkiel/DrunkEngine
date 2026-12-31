use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{ProjectError, ProjectSettings, files, sections::PlayerSettings, storage};

const PROJECT_FILE: &str = "project.json";
const ASSETS_FOLDER: &str = "Assets";
const SETTINGS_FOLDER: &str = "ProjectSettings";
const FORMAT_VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
struct ProjectFile {
    format_version: u32,
    name: String,
}

/// An open project.
#[derive(Debug)]
pub struct Project {
    root: PathBuf,
    name: String,
    pub settings: ProjectSettings,
}

impl Project {
    /// Creates the folder `name` inside `location` with a new project in it.
    pub fn create(location: &Path, name: &str) -> Result<Self, ProjectError> {
        let name = name.trim();
        if !is_valid_name(name) {
            return Err(ProjectError::InvalidName(name.to_owned()));
        }
        let root = location.join(name);
        if root.exists() {
            let mut entries =
                fs::read_dir(&root).map_err(|source| files::io_error(&root, source))?;
            if entries.next().is_some() {
                return Err(ProjectError::FolderNotEmpty(root));
            }
        }

        let mut project = Self::new(root, name.to_owned());
        project.settings.set(&PlayerSettings {
            product_name: name.to_owned(),
            ..Default::default()
        })?;
        project.settings.save()?;
        let assets = project.assets_folder();
        fs::create_dir_all(&assets).map_err(|source| files::io_error(&assets, source))?;
        // Last, because this file is what makes the folder a project.
        files::write_json(
            &project.root.join(PROJECT_FILE),
            &ProjectFile {
                format_version: FORMAT_VERSION,
                name: project.name.clone(),
            },
        )?;
        Ok(project)
    }

    pub fn open(root: &Path) -> Result<Self, ProjectError> {
        let file: ProjectFile = files::read_json(&root.join(PROJECT_FILE))?
            .ok_or_else(|| ProjectError::NotAProject(root.to_owned()))?;
        if file.format_version > FORMAT_VERSION {
            return Err(ProjectError::UnsupportedVersion {
                found: file.format_version,
                supported: FORMAT_VERSION,
            });
        }
        let path = root.to_owned();
        // Absolute, so that it can be stored in the list of recent projects.
        let root = if storage::is_packed(root) {
            root.to_owned()
        } else {
            let root = root.canonicalize();
            root.map_err(|source| files::io_error(&path, source))?
        };
        Ok(Self::new(root, file.name))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where scenes and all other files of the game are. It may not exist.
    pub fn assets_folder(&self) -> PathBuf {
        self.root.join(ASSETS_FOLDER)
    }

    /// How [`BuildScene`](crate::sections::BuildScene) refers to a scene. `None` if it is not
    /// below `Assets`.
    pub fn scene_name(&self, path: &Path) -> Option<String> {
        let path = path.strip_prefix(self.assets_folder()).ok()?;
        let parts = path
            .components()
            .map(|part| part.as_os_str().to_string_lossy());
        Some(parts.collect::<Vec<_>>().join("/"))
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    fn new(root: PathBuf, name: String) -> Self {
        let settings = ProjectSettings::new(root.join(SETTINGS_FOLDER));
        Self {
            root,
            name,
            settings,
        }
    }
}

/// Whether a name can be used for a file or folder on every system.
pub(crate) fn is_valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.ends_with('.')
        && !name
            .chars()
            .any(|c| c.is_control() || r#"/\:*?"<>|"#.contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SettingsSection, sections::TimeSettings, test_folder::TestFolder};

    #[test]
    fn created_project_can_be_opened() {
        let folder = TestFolder::new();
        let created = Project::create(&folder.0, " My Game ").unwrap();
        assert_eq!(created.name(), "My Game");
        assert!(created.assets_folder().is_dir());

        let mut opened = Project::open(created.root()).unwrap();
        assert_eq!(opened.name(), "My Game");
        let player: PlayerSettings = opened.settings.get().unwrap();
        assert_eq!(player.product_name, "My Game");
    }

    #[test]
    fn existing_files_are_not_overwritten() {
        let folder = TestFolder::new();
        Project::create(&folder.0, "Game").unwrap();
        assert!(matches!(
            Project::create(&folder.0, "Game"),
            Err(ProjectError::FolderNotEmpty(_))
        ));
    }

    #[test]
    fn invalid_names_and_folders_are_rejected() {
        let folder = TestFolder::new();
        for name in ["", "  ", "..", "a/b", "a\\b", "what?"] {
            assert!(matches!(
                Project::create(&folder.0, name),
                Err(ProjectError::InvalidName(_))
            ));
        }
        assert!(matches!(
            Project::open(&folder.0),
            Err(ProjectError::NotAProject(_))
        ));
    }

    #[test]
    fn newer_format_is_rejected() {
        let folder = TestFolder::new();
        fs::write(
            folder.0.join(PROJECT_FILE),
            r#"{"format_version": 2, "name": "Future"}"#,
        )
        .unwrap();
        assert!(matches!(
            Project::open(&folder.0),
            Err(ProjectError::UnsupportedVersion { found: 2, .. })
        ));
    }

    #[test]
    fn settings_are_saved_only_when_changed() {
        let folder = TestFolder::new();
        let mut project = Project::create(&folder.0, "Game").unwrap();
        let mut time: TimeSettings = project.settings.get().unwrap();
        assert!(!project.settings.set(&time).unwrap());
        assert!(!project.settings.has_unsaved_changes());

        time.time_scale = 0.5;
        assert!(project.settings.set(&time).unwrap());
        assert!(project.settings.has_unsaved_changes());
        project.settings.save().unwrap();
        assert!(!project.settings.has_unsaved_changes());

        let mut reopened = Project::open(project.root()).unwrap();
        assert_eq!(reopened.settings.get::<TimeSettings>().unwrap(), time);
    }

    #[test]
    fn missing_fields_use_defaults_and_invalid_files_are_kept() {
        let folder = TestFolder::new();
        let mut project = Project::create(&folder.0, "Game").unwrap();
        let path = project
            .root()
            .join(SETTINGS_FOLDER)
            .join(format!("{}.json", TimeSettings::ID));

        fs::write(&path, r#"{"time_scale": "fast"}"#).unwrap();
        assert!(matches!(
            project.settings.get::<TimeSettings>(),
            Err(ProjectError::Json { .. })
        ));
        project.settings.save().unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("fast"));

        fs::write(&path, r#"{"time_scale": 2.0}"#).unwrap();
        let time: TimeSettings = project.settings.get().unwrap();
        assert_eq!(time.time_scale, 2.0);
        assert_eq!(time.fixed_timestep, TimeSettings::default().fixed_timestep);
    }
}
