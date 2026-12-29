use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    hash::{BuildHasher, RandomState},
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

use engine_project::{ProjectError, assets, read_json, write_json};
use serde::{Deserialize, Serialize};

use crate::{
    AssetId, FIRST_PROJECT_ID, SpriteView, TextureAsset, TextureSettings, builtin, font::FontAsset,
};

pub fn is_image(path: &Path) -> bool {
    has_extension(path, &["png", "jpg", "jpeg"])
}

pub fn is_font(path: &Path) -> bool {
    has_extension(path, &["ttf", "otf"])
}

pub fn is_input_actions(path: &Path) -> bool {
    has_extension(path, &[assets::INPUT_ACTIONS_EXTENSION])
}

/// Whether the library imports a file.
fn is_asset(path: &Path) -> bool {
    is_image(path) || is_font(path) || is_input_actions(path)
}

/// A file with input actions. `engine_input` knows what is in it.
#[derive(Clone, Debug)]
pub struct InputActionsAsset {
    pub id: AssetId,
    /// That of the file, without its extension.
    pub name: String,
    pub path: PathBuf,
    pub text: String,
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .is_some_and(|found| extensions.iter().any(|e| found.eq_ignore_ascii_case(e)))
}

/// The contents of a `.meta` file.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Meta {
    id: AssetId,
    #[serde(skip_serializing_if = "Option::is_none")]
    texture: Option<TextureSettings>,
}

/// When a file and its `.meta` were changed.
type FileTimes = [Option<SystemTime>; 2];

#[derive(Clone, Copy)]
struct FileState {
    id: AssetId,
    times: FileTimes,
}

/// Files that are different from what the library knows, see [`AssetLibrary::check`].
pub struct AssetChanges {
    files: BTreeMap<PathBuf, FileTimes>,
}

/// The assets of a project, and those of the engine.
///
/// Files that cannot be read are reported once, and again when they change.
#[derive(Clone)]
pub struct AssetLibrary {
    /// The `Assets` folder. `None` without a project.
    root: Option<PathBuf>,
    textures: HashMap<AssetId, Arc<TextureAsset>>,
    fonts: HashMap<AssetId, Arc<FontAsset>>,
    input_actions: HashMap<AssetId, Arc<InputActionsAsset>>,
    files: BTreeMap<PathBuf, FileState>,
}

impl Default for AssetLibrary {
    fn default() -> Self {
        let textures = builtin::textures().map(|texture| (texture.id, Arc::new(texture)));
        let font = FontAsset::builtin().map(|font| (font.id, Arc::new(font)));
        Self {
            root: None,
            textures: textures.into(),
            fonts: font.into_iter().collect(),
            input_actions: HashMap::new(),
            files: BTreeMap::new(),
        }
    }
}

impl AssetLibrary {
    /// Imports everything in an `Assets` folder.
    pub fn open(root: PathBuf) -> Self {
        let mut library = Self {
            root: Some(root),
            ..Default::default()
        };
        if let Some(changes) = library.check() {
            library.apply(changes);
        }
        library
    }

    pub fn texture(&self, id: AssetId) -> Option<&Arc<TextureAsset>> {
        self.textures.get(&id)
    }

    /// All images, those of the engine first and the others sorted by path.
    pub fn textures(&self) -> Vec<&Arc<TextureAsset>> {
        let mut textures: Vec<_> = self.textures.values().collect();
        textures.sort_by_key(|texture| {
            let engine_id = texture.path().is_none().then_some(texture.id);
            (texture.path(), engine_id)
        });
        textures
    }

    pub fn texture_at(&self, path: &Path) -> Option<&Arc<TextureAsset>> {
        self.texture(self.files.get(path)?.id)
    }

    pub fn sprite(&self, texture: AssetId, sprite: u32) -> Option<SpriteView<'_>> {
        self.textures.get(&texture)?.sprite(sprite)
    }

    /// The font with this id, or that of the engine.
    pub fn font(&self, id: AssetId) -> Option<&Arc<FontAsset>> {
        self.fonts.get(&id).or_else(|| self.fonts.get(&0))
    }

    pub fn has_font(&self, id: AssetId) -> bool {
        self.fonts.contains_key(&id)
    }

    /// All fonts sorted by name. That of the engine has the id 0.
    pub fn fonts(&self) -> Vec<&Arc<FontAsset>> {
        let mut fonts: Vec<_> = self.fonts.values().collect();
        fonts.sort_by_key(|font| (font.id != 0, &font.name));
        fonts
    }

    pub fn input_actions(&self, id: AssetId) -> Option<&Arc<InputActionsAsset>> {
        self.input_actions.get(&id)
    }

    pub fn input_actions_at(&self, path: &Path) -> Option<&Arc<InputActionsAsset>> {
        self.input_actions(self.files.get(path)?.id)
    }

    /// All files with input actions, sorted by path.
    pub fn all_input_actions(&self) -> Vec<&Arc<InputActionsAsset>> {
        let mut assets: Vec<_> = self.input_actions.values().collect();
        assets.sort_by_key(|asset| &asset.path);
        assets
    }

    /// The sprites at a path below `Assets` without extension, for example those in the
    /// image `Enemies/Slime`, or the one with the name `Jump` for `Enemies/Slime/Jump`.
    /// With `in_folders`, also everything in the folder at this path. Sorted by path.
    pub fn find_sprites(&self, path: &str, in_folders: bool) -> Vec<(AssetId, u32)> {
        let Some(root) = &self.root else {
            return Vec::new();
        };
        let path = root.join(path.trim_matches('/'));
        let mut result = Vec::new();
        for (file, state) in &self.files {
            let Some(texture) = self.texture(state.id) else {
                continue;
            };
            let name = file.with_extension("");
            let is_found = |sprite: u32| {
                name == path
                    || (in_folders && file.starts_with(&path))
                    || (path.parent() == Some(&name)
                        && texture.sprite(sprite).is_some_and(|sprite| {
                            path.file_name().is_some_and(|name| name == sprite.name)
                        }))
            };
            let found = texture.sprite_ids().into_iter().filter(|id| is_found(*id));
            result.extend(found.map(|sprite| (texture.id, sprite)));
        }
        result
    }

    /// The font at a path below `Assets` without extension.
    pub fn find_font(&self, path: &str) -> Option<AssetId> {
        let path = self.root.as_ref()?.join(path.trim_matches('/'));
        let mut files = self.files.iter();
        files
            .find(|(file, _)| is_font(file) && file.with_extension("") == path)
            .map(|(_, state)| state.id)
    }

    /// Changes how an image is imported, and saves that.
    pub fn set_texture_settings(
        &mut self,
        path: &Path,
        settings: TextureSettings,
    ) -> Result<(), ProjectError> {
        let Some(id) = self.files.get(path).map(|file| file.id) else {
            return Ok(());
        };
        let meta = Meta {
            id,
            texture: Some(settings.clone()),
        };
        write_json(&assets::meta_path(path), &meta)?;
        self.import(path, id, Some(settings));
        self.files.insert(
            path.to_owned(),
            FileState {
                id,
                times: file_times(path),
            },
        );
        Ok(())
    }

    /// Looks for files that were added, removed or changed. `None` if there are none.
    pub fn check(&self) -> Option<AssetChanges> {
        let mut files = BTreeMap::new();
        if let Some(root) = &self.root {
            find_files(root, &mut files);
        }
        let is_same = files.len() == self.files.len()
            && files
                .iter()
                .zip(&self.files)
                .all(|(new, old)| new.0 == old.0 && *new.1 == old.1.times);
        (!is_same).then_some(AssetChanges { files })
    }

    /// Imports the changed files, and forgets the removed ones.
    pub fn apply(&mut self, changes: AssetChanges) {
        let mut old = std::mem::take(&mut self.files);
        let mut used: HashSet<AssetId> = HashSet::new();
        for (path, times) in changes.files {
            let known = old.remove(&path);
            if let Some(known) = known.as_ref().filter(|known| known.times == times)
                && used.insert(known.id)
            {
                self.files.insert(
                    path,
                    FileState {
                        id: known.id,
                        times,
                    },
                );
                continue;
            }
            let meta_path = assets::meta_path(&path);
            let meta = match read_json::<Meta>(&meta_path) {
                Ok(meta) => meta,
                Err(error) => {
                    // It may be half written, or have a conflict from version control.
                    // Replacing it would lose the id.
                    log::error!("{error}");
                    if let Some(known) = known {
                        used.insert(known.id);
                        let id = known.id;
                        self.files.insert(path, FileState { id, times });
                    }
                    continue;
                }
            };
            let is_new = meta.as_ref().is_none_or(|meta| {
                // Another file has the same id if both were copied.
                meta.id < FIRST_PROJECT_ID || used.contains(&meta.id)
            });
            let mut meta = meta.unwrap_or(Meta {
                id: 0,
                texture: None,
            });
            if is_new {
                meta.id = new_id(&path);
                if let Err(error) = write_json(&meta_path, &meta) {
                    log::error!("{error}");
                }
            }
            used.insert(meta.id);
            self.import(&path, meta.id, meta.texture);
            let times = file_times(&path);
            self.files.insert(path, FileState { id: meta.id, times });
        }
        let keep = |id: &AssetId| *id < FIRST_PROJECT_ID || used.contains(id);
        self.textures.retain(|id, _| keep(id));
        self.fonts.retain(|id, _| keep(id));
        self.input_actions.retain(|id, _| keep(id));
    }

    fn import(&mut self, path: &Path, id: AssetId, settings: Option<TextureSettings>) {
        let result = if is_image(path) {
            TextureAsset::from_file(id, path.to_owned(), settings.unwrap_or_default()).map(
                |texture| {
                    self.textures.insert(id, Arc::new(texture));
                },
            )
        } else if is_input_actions(path) {
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            fs::read_to_string(path)
                .map_err(|error| error.to_string())
                .map(|text| {
                    let asset = InputActionsAsset {
                        id,
                        name: name.into_owned(),
                        path: path.to_owned(),
                        text,
                    };
                    self.input_actions.insert(id, Arc::new(asset));
                })
        } else {
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            fs::read(path)
                .map_err(|error| error.to_string())
                .and_then(|data| FontAsset::new(id, name.into_owned(), data))
                .map(|font| {
                    self.fonts.insert(id, Arc::new(font));
                })
        };
        if let Err(error) = result {
            log::error!("could not import {}: {error}", path.display());
            self.textures.remove(&id);
            self.fonts.remove(&id);
            self.input_actions.remove(&id);
        }
    }
}

fn file_times(path: &Path) -> FileTimes {
    [path.to_owned(), assets::meta_path(path)].map(|path| fs::metadata(path).ok()?.modified().ok())
}

fn find_files(folder: &Path, files: &mut BTreeMap<PathBuf, FileTimes>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        // Not through links, which could form a loop.
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            find_files(&path, files);
        } else if is_asset(&path) {
            let times = file_times(&path);
            files.insert(path, times);
        }
    }
}

/// A random id. It is short enough for programs that read JSON numbers as `f64`.
fn new_id(path: &Path) -> AssetId {
    const BITS: u32 = 52;
    // Every `RandomState` is different.
    let random = RandomState::new().hash_one((path, SystemTime::now()));
    (random >> (64 - BITS)).max(FIRST_PROJECT_ID)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use image::{Rgba, RgbaImage};

    use super::*;
    use crate::{SpriteData, SpriteMode, SpriteRect};

    struct TestFolder(PathBuf);

    impl TestFolder {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("engine_assets_{}_{number}", std::process::id());
            let path = std::env::temp_dir().join(name);
            fs::create_dir_all(path.join("Enemies")).unwrap();
            Self(path)
        }

        fn image(&self, name: &str, size: u32) -> PathBuf {
            let path = self.0.join(name);
            RgbaImage::from_pixel(size, size, Rgba([255, 0, 0, 128]))
                .save(&path)
                .unwrap();
            path
        }
    }

    impl Drop for TestFolder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn files_keep_their_id() {
        let folder = TestFolder::new();
        let path = folder.image("Enemies/Slime.png", 8);
        let mut library = AssetLibrary::open(folder.0.clone());
        assert!(library.check().is_none());
        let texture = library.texture_at(&path).unwrap().clone();
        assert_eq!((texture.name.as_str(), texture.size), ("Slime", [8, 8]));
        assert_eq!(texture.load(4).unwrap().size, [4, 4]);
        let find = |path| library.find_sprites(path, false).len();
        assert_eq!(
            (find("Enemies/Slime"), find("Enemies"), find("Slime")),
            (1, 0, 0)
        );
        assert_eq!(library.find_sprites("Enemies", true).len(), 1);

        // Renamed together with its settings, and copied.
        let renamed = folder.0.join("Goo.png");
        fs::rename(&path, &renamed).unwrap();
        fs::rename(assets::meta_path(&path), assets::meta_path(&renamed)).unwrap();
        let copy = folder.0.join("Hat.png");
        fs::copy(&renamed, &copy).unwrap();
        fs::copy(assets::meta_path(&renamed), assets::meta_path(&copy)).unwrap();
        let changes = library.check().unwrap();
        library.apply(changes);
        assert_eq!(library.texture_at(&renamed).unwrap().id, texture.id);
        assert_ne!(library.texture_at(&copy).unwrap().id, texture.id);
        assert!(library.texture_at(&path).is_none());
        assert!(library.check().is_none());

        fs::remove_file(&copy).unwrap();
        let changes = library.check().unwrap();
        library.apply(changes);
        assert_eq!(library.textures().len(), 3);
    }

    #[test]
    fn settings_are_saved() {
        let folder = TestFolder::new();
        let path = folder.image("Sheet.png", 32);
        let mut library = AssetLibrary::open(folder.0.clone());
        let settings = TextureSettings {
            pixels_per_unit: 16.0,
            sprite_mode: SpriteMode::Multiple,
            sprites: vec![SpriteData {
                id: 4,
                name: "Run".to_owned(),
                rect: SpriteRect::new(16, 0, 16, 64),
                pivot: [0.5, 0.0],
                border: Default::default(),
            }],
            ..Default::default()
        };
        library
            .set_texture_settings(&path, settings.clone())
            .unwrap();
        assert!(library.check().is_none());
        let library = AssetLibrary::open(folder.0.clone());
        let texture = library.texture_at(&path).unwrap();
        assert_eq!(texture.settings, settings);
        let sprite = library.sprite(texture.id, 4).unwrap();
        // The part outside of the image is cut off.
        assert_eq!(sprite.size(), [1.0, 2.0]);
        assert_eq!(sprite.uv(), [0.5, 0.0, 1.0, 1.0]);
        assert!(library.sprite(texture.id, 1).is_none());
        assert_eq!(library.find_sprites("Sheet/Run", false), [(texture.id, 4)]);
        assert!(library.find_sprites("Sheet/Jump", false).is_empty());
    }

    #[test]
    fn input_actions_are_found() {
        let folder = TestFolder::new();
        let path = folder.0.join("Controls.inputactions");
        fs::write(&path, "{}").unwrap();
        let mut library = AssetLibrary::open(folder.0.clone());
        let asset = library.input_actions_at(&path).unwrap().clone();
        assert_eq!(
            (asset.name.as_str(), asset.text.as_str()),
            ("Controls", "{}")
        );
        assert_eq!(library.all_input_actions().len(), 1);
        fs::remove_file(&path).unwrap();
        let changes = library.check().unwrap();
        library.apply(changes);
        assert!(library.input_actions(asset.id).is_none());
    }

    #[test]
    fn broken_files_are_left_out() {
        let folder = TestFolder::new();
        let path = folder.0.join("Broken.png");
        fs::write(&path, "no image").unwrap();
        let library = AssetLibrary::open(folder.0.clone());
        assert!(library.texture_at(&path).is_none());
        assert!(library.check().is_none());
    }
}
