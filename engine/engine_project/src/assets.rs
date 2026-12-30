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

/// Extension of files with input actions.
pub const INPUT_ACTIONS_EXTENSION: &str = "inputactions";

/// Extension of materials.
pub const MATERIAL_EXTENSION: &str = "mat";

/// Extension of prefabs.
pub const PREFAB_EXTENSION: &str = "prefab";

/// The extension of animation clips.
pub const CLIP_EXTENSION: &str = "anim";

/// The extension of animator controllers.
pub const CONTROLLER_EXTENSION: &str = "controller";

/// The extension of files with the values of a component.
pub const PRESET_EXTENSION: &str = "preset";

/// Extension of the files with import settings, added to the whole name of the asset.
const META_EXTENSION: &str = "meta";

/// The file with the import settings of an asset.
pub fn meta_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(META_EXTENSION);
    name.into()
}

fn is_meta(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == META_EXTENSION)
}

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
        if !asset.file_name().starts_with('.') && !is_meta(&asset.path) {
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
    let meta = meta_path(path);
    if meta.exists() {
        fs::rename(&meta, meta_path(&new_path)).map_err(|source| io_error(&meta, source))?;
    }
    Ok(new_path)
}

/// Moves a file or folder into another folder, and returns its new path.
pub fn move_into(path: &Path, folder: &Path) -> Result<PathBuf, ProjectError> {
    let Some(name) = path.file_name() else {
        return Err(ProjectError::InvalidName(path.display().to_string()));
    };
    let new_path = folder.join(name);
    if path.parent() == Some(folder) {
        return Ok(new_path);
    }
    if folder.starts_with(path) {
        return Err(ProjectError::InvalidName(new_path.display().to_string()));
    }
    // Moving would silently replace an existing file.
    if new_path.exists() {
        return Err(ProjectError::AlreadyExists(new_path));
    }
    fs::rename(path, &new_path).map_err(|source| io_error(path, source))?;
    let meta = meta_path(path);
    if meta.exists() {
        fs::rename(&meta, meta_path(&new_path)).map_err(|source| io_error(&meta, source))?;
    }
    Ok(new_path)
}

/// The paths without those that are inside of another one.
pub fn without_nested(paths: &[PathBuf]) -> Vec<PathBuf> {
    let is_nested = |path: &PathBuf| {
        let mut others = paths.iter();
        others.any(|other| other != path && path.starts_with(other))
    };
    paths
        .iter()
        .filter(|path| !is_nested(path))
        .cloned()
        .collect()
}

/// Moves a file or folder to the trash of the system.
pub fn delete(path: &Path) -> Result<(), ProjectError> {
    let to_trash = |path: &Path| {
        trash::delete(path).map_err(|source| ProjectError::Trash {
            path: path.to_owned(),
            source,
        })
    };
    to_trash(path)?;
    let meta = meta_path(path);
    if meta.exists() {
        to_trash(&meta)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_folder::TestFolder;

    #[test]
    fn lists_folders_first_and_skips_hidden_files() {
        let folder = TestFolder::new();
        fs::create_dir(folder.0.join("Zoo")).unwrap();
        for name in ["b.txt", "A.scene", ".hidden", "b.txt.meta"] {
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
    fn files_and_folders_can_be_moved() {
        let folder = TestFolder::new();
        let root = &folder.0;
        let [a, b] = ["a", "b"].map(|name| root.join(name));
        for path in [&a, &b] {
            fs::create_dir(path).unwrap();
            fs::write(path.join("x.mat"), "").unwrap();
        }
        fs::write(meta_path(&a.join("x.mat")), "").unwrap();
        fs::write(b.join("y.mat"), "").unwrap();
        assert!(move_into(&a, &a).is_err());
        assert!(matches!(
            move_into(&a.join("x.mat"), &b),
            Err(ProjectError::AlreadyExists(_))
        ));
        let moved = move_into(&a.join("x.mat"), root).unwrap();
        assert!(moved.exists() && meta_path(&moved).exists());
        let moved = move_into(&b, &a).unwrap();
        assert!(moved.join("y.mat").exists() && !b.exists());

        let paths = [a.clone(), a.join("b"), root.join("ab")];
        assert_eq!(without_nested(&paths), [a, root.join("ab")]);
    }

    #[test]
    fn rename_keeps_the_extension_and_never_overwrites() {
        let folder = TestFolder::new();
        let path = folder.0.join("a.scene");
        fs::write(&path, "a").unwrap();
        fs::write(meta_path(&path), "settings").unwrap();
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
        assert_eq!(fs::read_to_string(&renamed).unwrap(), "a");
        assert_eq!(meta_path(&renamed), folder.0.join("c.scene.meta"));
        assert!(meta_path(&renamed).exists() && !meta_path(&path).exists());
    }
}
