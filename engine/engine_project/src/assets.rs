//! Work with the files in the `Assets` folder of a project.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{ProjectError, files::io_error, project::is_valid_name};

/// Extension of scene files.
pub const SCENE_EXTENSION: &str = "scene";

/// Extension of scripts.
pub const SCRIPT_EXTENSION: &str = "cs";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetEntry {
    pub path: PathBuf,
    pub is_folder: bool,
}

impl AssetEntry {
    /// The name of the file, with its extension.
    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    pub fn is_scene(&self) -> bool {
        !self.is_folder && is_scene(&self.path)
    }
}

pub fn is_scene(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == SCENE_EXTENSION)
}

/// The visible contents of a folder: folders first, each group sorted by name.
pub fn list(folder: &Path) -> Result<Vec<AssetEntry>, ProjectError> {
    let error = |source| io_error(folder, source);
    let mut entries = Vec::new();
    for entry in fs::read_dir(folder).map_err(error)? {
        let path = entry.map_err(error)?.path();
        let asset = AssetEntry {
            is_folder: path.is_dir(),
            path,
        };
        if !asset.file_name().starts_with('.') {
            entries.push(asset);
        }
    }
    entries.sort_by_cached_key(|entry| (!entry.is_folder, entry.file_name().to_lowercase()));
    Ok(entries)
}

/// A path in `folder` that is not in use: `name`, or `name 1` and so on.
pub fn unused_path(folder: &Path, name: &str, extension: Option<&str>) -> PathBuf {
    let path = |number: u32| {
        let mut file_name = name.to_owned();
        if number > 0 {
            file_name += &format!(" {number}");
        }
        if let Some(extension) = extension {
            file_name += &format!(".{extension}");
        }
        folder.join(file_name)
    };
    (0..)
        .map(path)
        .find(|path| !path.exists())
        .unwrap_or_else(|| path(0))
}

/// Creates or replaces a text file.
pub fn write_text(path: &Path, text: &str) -> Result<(), ProjectError> {
    fs::write(path, text).map_err(|source| io_error(path, source))
}

/// Creates a folder with an unused name and returns its path.
pub fn create_folder(parent: &Path) -> Result<PathBuf, ProjectError> {
    let path = unused_path(parent, "New Folder", None);
    fs::create_dir_all(&path).map_err(|source| io_error(&path, source))?;
    Ok(path)
}

/// Renames a file or folder within its folder, and returns the new path. Files
/// keep their extension, so `name` must not contain it.
pub fn rename(path: &Path, name: &str) -> Result<PathBuf, ProjectError> {
    let name = name.trim();
    if !is_valid_name(name) {
        return Err(ProjectError::InvalidName(name.to_owned()));
    }
    let mut file_name = name.to_owned();
    if !path.is_dir()
        && let Some(extension) = path.extension()
    {
        file_name += &format!(".{}", extension.to_string_lossy());
    }
    let new_path = path.with_file_name(file_name);
    if new_path == path {
        return Ok(new_path);
    }
    // Renaming would silently replace an existing file.
    if new_path.exists() {
        return Err(ProjectError::AlreadyExists(new_path));
    }
    fs::rename(path, &new_path).map_err(|source| io_error(path, source))?;
    Ok(new_path)
}

/// Moves a file or folder to the trash of the system.
pub fn delete(path: &Path) -> Result<(), ProjectError> {
    trash::delete(path).map_err(|source| ProjectError::Trash {
        path: path.to_owned(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_folder::TestFolder;

    #[test]
    fn lists_folders_first_and_skips_hidden_files() {
        let folder = TestFolder::new();
        fs::create_dir(folder.0.join("Zoo")).unwrap();
        for name in ["b.txt", "A.scene", ".hidden"] {
            fs::write(folder.0.join(name), "").unwrap();
        }
        let entries = list(&folder.0).unwrap();
        let names: Vec<_> = entries.iter().map(AssetEntry::file_name).collect();
        assert_eq!(names, ["Zoo", "A.scene", "b.txt"]);
        assert!(entries[1].is_scene());
    }

    #[test]
    fn new_names_are_unique() {
        let folder = TestFolder::new();
        let first = create_folder(&folder.0).unwrap();
        let second = create_folder(&folder.0).unwrap();
        assert!(first.ends_with("New Folder"));
        assert!(second.ends_with("New Folder 1"));
    }

    #[test]
    fn rename_keeps_the_extension_and_never_overwrites() {
        let folder = TestFolder::new();
        let path = folder.0.join("a.scene");
        fs::write(&path, "a").unwrap();
        fs::write(folder.0.join("b.scene"), "b").unwrap();

        assert!(matches!(
            rename(&path, "b"),
            Err(ProjectError::AlreadyExists(_))
        ));
        assert!(matches!(
            rename(&path, "../c"),
            Err(ProjectError::InvalidName(_))
        ));
        let renamed = rename(&path, "c").unwrap();
        assert!(renamed.ends_with("c.scene"));
        assert_eq!(fs::read_to_string(renamed).unwrap(), "a");
    }
}
