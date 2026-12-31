use std::{
    collections::{BTreeMap, HashMap, HashSet},
    hash::{BuildHasher, RandomState},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::SystemTime,
};

use engine_project::{ProjectError, assets, read_json, storage, write_json};
use serde::{Deserialize, Serialize};

use crate::{
    AssetId, AudioClipAsset, FIRST_PROJECT_ID, MaterialAsset, MaterialData, ModelAsset,
    ModelSettings, PresetAsset, PresetData, SpriteView, TextureAsset, TextureReference,
    TextureSettings,
    animation::{
        AnimationClip, AnimationType, Avatar, ClipAsset, ClipReference, ControllerAsset,
        ControllerData,
    },
    builtin,
    font::{FontAsset, FontSettings},
    mesh::{BUILTIN_MESHES, MeshAsset, PrimitiveMesh},
    model::{ImageSource, MODEL_EXTENSIONS},
    preset::{IMPORT_MODEL, IMPORT_TEXTURE},
};

pub fn is_image(path: &Path) -> bool {
    has_extension(path, &["png", "jpg", "jpeg", "tga", "bmp", "hdr"])
}

pub fn is_font(path: &Path) -> bool {
    has_extension(path, &["ttf", "otf"])
}

pub fn is_input_actions(path: &Path) -> bool {
    has_extension(path, &[assets::INPUT_ACTIONS_EXTENSION])
}

pub fn is_model(path: &Path) -> bool {
    has_extension(path, &MODEL_EXTENSIONS)
}

pub fn is_material(path: &Path) -> bool {
    has_extension(path, &[assets::MATERIAL_EXTENSION])
}

pub fn is_prefab(path: &Path) -> bool {
    has_extension(path, &[assets::PREFAB_EXTENSION])
}

/// Whether the file is an animation clip. Models can also contain clips.
pub fn is_clip(path: &Path) -> bool {
    has_extension(path, &[assets::CLIP_EXTENSION])
}

/// Whether the file is a sound.
pub fn is_audio(path: &Path) -> bool {
    has_extension(path, &["wav", "ogg", "mp3", "flac"])
}

pub fn is_controller(path: &Path) -> bool {
    has_extension(path, &[assets::CONTROLLER_EXTENSION])
}

pub fn is_preset(path: &Path) -> bool {
    has_extension(path, &[assets::PRESET_EXTENSION])
}

/// Whether the library imports a file.
fn is_asset(path: &Path) -> bool {
    is_image(path)
        || is_font(path)
        || is_input_actions(path)
        || is_model(path)
        || is_material(path)
        || is_prefab(path)
        || is_clip(path)
        || is_controller(path)
        || is_audio(path)
        || is_preset(path)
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

/// A file with objects that scenes can contain many times. `engine_scene` knows what is in it.
#[derive(Clone, Debug)]
pub struct PrefabAsset {
    pub id: AssetId,
    /// That of the file, without its extension.
    pub name: String,
    pub path: PathBuf,
    /// Different whenever the contents may be.
    pub version: u64,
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
    #[serde(flatten)]
    settings: ImportSettings,
}

/// Those for the kind of the file. The others are empty.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub texture: Option<TextureSettings>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelSettings>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<FontSettings>,
}

impl ImportSettings {
    /// Those for new files, from presets for import settings.
    pub fn from_presets<'a>(presets: impl IntoIterator<Item = &'a PresetData>) -> Self {
        fn read<T: for<'de> Deserialize<'de>>(preset: &PresetData) -> Option<T> {
            serde_json::from_value(preset.values.clone())
                .inspect_err(|error| log::error!("could not use a preset: {error}"))
                .ok()
        }
        let mut settings = Self::default();
        for preset in presets {
            match preset.target.as_str() {
                IMPORT_TEXTURE => settings.texture = read(preset),
                IMPORT_MODEL => settings.model = read(preset),
                _ => {}
            }
        }
        settings
    }

    /// Only those for a file.
    fn for_file(&self, path: &Path) -> Self {
        Self {
            texture: self.texture.clone().filter(|_| is_image(path)),
            model: self.model.clone().filter(|_| is_model(path)),
            // Refers to other fonts, so there is nothing that fits all.
            font: None,
        }
    }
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
    models: HashMap<AssetId, Arc<ModelAsset>>,
    materials: HashMap<AssetId, Arc<MaterialAsset>>,
    prefabs: HashMap<AssetId, Arc<PrefabAsset>>,
    clips: HashMap<AssetId, Arc<ClipAsset>>,
    controllers: HashMap<AssetId, Arc<ControllerAsset>>,
    sounds: HashMap<AssetId, Arc<AudioClipAsset>>,
    presets: HashMap<AssetId, Arc<PresetAsset>>,
    /// For files that were not in the project before.
    new_file_settings: ImportSettings,
    default_material: Arc<MaterialAsset>,
    files: BTreeMap<PathBuf, FileState>,
}

impl Default for AssetLibrary {
    fn default() -> Self {
        let textures = builtin::textures().map(|texture| (texture.id, Arc::new(texture)));
        let fonts = FontAsset::builtin().map(|font| (font.id, Arc::new(font)));
        Self {
            root: None,
            textures: textures.into(),
            fonts: fonts.collect(),
            input_actions: HashMap::new(),
            models: HashMap::new(),
            materials: HashMap::new(),
            prefabs: HashMap::new(),
            clips: HashMap::new(),
            controllers: HashMap::new(),
            sounds: HashMap::new(),
            presets: HashMap::new(),
            new_file_settings: ImportSettings::default(),
            default_material: MaterialAsset::builtin(),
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

    /// The `Assets` folder. `None` without a project.
    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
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

    /// The person that a model is: its own avatar, or that of the model that it refers to.
    /// `None` for models that are no persons.
    pub fn avatar(&self, model: AssetId) -> Option<Arc<Avatar>> {
        let model = self.models.get(&model)?;
        if model.settings.animation_type != AnimationType::Humanoid {
            return None;
        }
        let source = model.settings.avatar.source;
        let model = self.models.get(&source).unwrap_or(model);
        model.own_avatar()?.ok().cloned()
    }

    /// The font with this id, or that of the engine.
    pub fn font(&self, id: AssetId) -> Option<&Arc<FontAsset>> {
        self.fonts.get(&id).or_else(|| self.fonts.get(&0))
    }

    /// The font at a path.
    pub fn font_at(&self, path: &Path) -> Option<&Arc<FontAsset>> {
        self.fonts.get(&self.files.get(path)?.id)
    }

    pub fn has_font(&self, id: AssetId) -> bool {
        self.fonts.contains_key(&id)
    }

    /// All fonts sorted by name, those of the engine first.
    pub fn fonts(&self) -> Vec<&Arc<FontAsset>> {
        let mut fonts: Vec<_> = self.fonts.values().collect();
        fonts.sort_by_key(|font| (font.path().is_some(), &font.name));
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

    pub fn model(&self, id: AssetId) -> Option<&Arc<ModelAsset>> {
        self.models.get(&id)
    }

    pub fn model_at(&self, path: &Path) -> Option<&Arc<ModelAsset>> {
        self.model(self.files.get(path)?.id)
    }

    /// All models, sorted by path.
    pub fn models(&self) -> Vec<&Arc<ModelAsset>> {
        let mut models: Vec<_> = self.models.values().collect();
        models.sort_by_key(|model| &model.path);
        models
    }

    /// A mesh of the engine or in a model. This can read the file of the model.
    pub fn mesh(&self, asset: AssetId, mesh: u32) -> Option<&Arc<MeshAsset>> {
        if asset == BUILTIN_MESHES {
            return PrimitiveMesh::from_id(mesh).map(PrimitiveMesh::asset);
        }
        self.model(asset)?.mesh(mesh)
    }

    /// The material of objects that have none.
    pub fn default_material(&self) -> &Arc<MaterialAsset> {
        &self.default_material
    }

    /// A material in a file of its own, or the one with the id `material` in a model. The
    /// settings of the model can put another one in its place.
    pub fn material(&self, asset: AssetId, material: u32) -> Option<&Arc<MaterialAsset>> {
        if let Some(found) = self.materials.get(&asset) {
            return Some(found);
        }
        let model = self.model(asset)?;
        let own = model.material(material)?;
        let replaced = model.settings.materials.get(&own.name);
        replaced.and_then(|id| self.materials.get(id)).or(Some(own))
    }

    pub fn material_at(&self, path: &Path) -> Option<&Arc<MaterialAsset>> {
        self.materials.get(&self.files.get(path)?.id)
    }

    /// All materials in files of their own with their ids, sorted by path.
    pub fn materials(&self) -> Vec<(AssetId, &Arc<MaterialAsset>)> {
        let mut materials: Vec<_> = self.materials.iter().map(|(id, m)| (*id, m)).collect();
        materials.sort_by_key(|(_, material)| &material.path);
        materials
    }

    /// The image that a material uses.
    pub fn material_texture(&self, reference: TextureReference) -> Option<&Arc<TextureAsset>> {
        if let Some(texture) = self.texture(reference.asset) {
            return Some(texture);
        }
        let model = self.model(reference.asset)?;
        match &model.data().ok()?.image(reference.image)?.source {
            ImageSource::Embedded(texture) => Some(texture),
            ImageSource::File(path) => self.texture_at(path),
            ImageSource::Missing(_) => None,
        }
    }

    pub fn prefab(&self, id: AssetId) -> Option<&Arc<PrefabAsset>> {
        self.prefabs.get(&id)
    }

    pub fn prefab_at(&self, path: &Path) -> Option<&Arc<PrefabAsset>> {
        self.prefab(self.files.get(path)?.id)
    }

    /// All prefabs, sorted by path.
    pub fn prefabs(&self) -> Vec<&Arc<PrefabAsset>> {
        let mut prefabs: Vec<_> = self.prefabs.values().collect();
        prefabs.sort_by_key(|prefab| &prefab.path);
        prefabs
    }

    /// A clip in a file of its own, or in a model. This can read the file of the model.
    pub fn clip(&self, reference: ClipReference) -> Option<&Arc<ClipAsset>> {
        match self.clips.get(&reference.asset) {
            Some(clip) => Some(clip),
            None => self.model(reference.asset)?.clip(reference.clip),
        }
    }

    pub fn clip_at(&self, path: &Path) -> Option<&Arc<ClipAsset>> {
        self.clips.get(&self.files.get(path)?.id)
    }

    /// All clips, first those in files of their own, sorted by path. Models are only read
    /// if `read_models` is true.
    pub fn all_clips(&self, read_models: bool) -> Vec<(ClipReference, &Arc<ClipAsset>)> {
        let own = self.clips.iter().map(|(asset, clip)| {
            let reference = ClipReference {
                asset: *asset,
                clip: 0,
            };
            (reference, clip)
        });
        let mut clips: Vec<_> = own.collect();
        clips.sort_by_key(|(_, clip)| &clip.path);
        for model in self.models() {
            let data = if read_models {
                model.data().ok()
            } else {
                model.loaded()
            };
            clips.extend(data.into_iter().flat_map(|data| &data.clips).map(|clip| {
                let reference = ClipReference {
                    asset: model.id,
                    clip: clip.id,
                };
                (reference, &clip.asset)
            }));
        }
        clips
    }

    pub fn controller(&self, id: AssetId) -> Option<&Arc<ControllerAsset>> {
        self.controllers.get(&id)
    }

    pub fn controller_at(&self, path: &Path) -> Option<&Arc<ControllerAsset>> {
        self.controller(self.files.get(path)?.id)
    }

    /// All animator controllers, sorted by path.
    pub fn controllers(&self) -> Vec<&Arc<ControllerAsset>> {
        let mut controllers: Vec<_> = self.controllers.values().collect();
        controllers.sort_by_key(|controller| &controller.path);
        controllers
    }

    /// A sound.
    pub fn audio(&self, id: AssetId) -> Option<&Arc<AudioClipAsset>> {
        self.sounds.get(&id)
    }

    pub fn audio_at(&self, path: &Path) -> Option<&Arc<AudioClipAsset>> {
        self.audio(self.files.get(path)?.id)
    }

    /// All sounds, sorted by path.
    pub fn sounds(&self) -> Vec<&Arc<AudioClipAsset>> {
        let mut sounds: Vec<_> = self.sounds.values().collect();
        sounds.sort_by_key(|sound| &sound.path);
        sounds
    }

    pub fn preset(&self, id: AssetId) -> Option<&Arc<PresetAsset>> {
        self.presets.get(&id)
    }

    pub fn preset_at(&self, path: &Path) -> Option<&Arc<PresetAsset>> {
        self.preset(self.files.get(path)?.id)
    }

    /// All presets, sorted by path.
    pub fn presets(&self) -> Vec<&Arc<PresetAsset>> {
        let mut presets: Vec<_> = self.presets.values().collect();
        presets.sort_by_key(|preset| &preset.path);
        presets
    }

    /// Sets how files are imported that are new in the project.
    pub fn set_new_file_settings(&mut self, settings: ImportSettings) {
        self.new_file_settings = settings;
    }

    pub fn new_file_settings(&self) -> &ImportSettings {
        &self.new_file_settings
    }

    /// The id of the file at a path.
    pub fn id_at(&self, path: &Path) -> Option<AssetId> {
        self.files.get(path).map(|file| file.id)
    }

    /// The model or material at a path below `Assets` without extension.
    pub fn find(&self, path: &str, kind: fn(&Path) -> bool) -> Option<AssetId> {
        let path = self.root.as_ref()?.join(path.trim_matches('/'));
        let mut files = self.files.iter();
        files
            .find(|(file, _)| kind(file) && file.with_extension("") == path)
            .map(|(_, state)| state.id)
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
        self.find(path, is_font)
    }

    /// Changes how an image is imported, and saves that.
    pub fn set_texture_settings(
        &mut self,
        path: &Path,
        settings: TextureSettings,
    ) -> Result<(), ProjectError> {
        let settings = ImportSettings {
            texture: Some(settings),
            ..Default::default()
        };
        self.set_settings(path, settings)
    }

    /// Changes how a model is imported, and saves that.
    pub fn set_model_settings(
        &mut self,
        path: &Path,
        settings: ModelSettings,
    ) -> Result<(), ProjectError> {
        let settings = ImportSettings {
            model: Some(settings),
            ..Default::default()
        };
        self.set_settings(path, settings)
    }

    /// Changes which fonts belong to a font, and saves that.
    pub fn set_font_settings(
        &mut self,
        path: &Path,
        settings: FontSettings,
    ) -> Result<(), ProjectError> {
        let settings = ImportSettings {
            font: Some(settings),
            ..Default::default()
        };
        self.set_settings(path, settings)
    }

    fn set_settings(&mut self, path: &Path, settings: ImportSettings) -> Result<(), ProjectError> {
        let Some(id) = self.id_at(path) else {
            return Ok(());
        };
        let meta = Meta { id, settings };
        write_json(&assets::meta_path(path), &meta)?;
        self.import(path, id, meta.settings);
        self.remember(path, id);
        Ok(())
    }

    /// Changes a material without saving it, for example while a value is dragged.
    pub fn set_material(&mut self, path: &Path, data: MaterialData) {
        if let Some(id) = self.id_at(path) {
            self.insert_material(id, path, data);
        }
    }

    /// Writes a material to its file.
    pub fn save_material(&mut self, path: &Path) -> Result<(), ProjectError> {
        if let Some(material) = self.material_at(path) {
            write_json(path, &material.data)?;
        }
        if let Some(id) = self.id_at(path) {
            self.remember(path, id);
        }
        Ok(())
    }

    /// Makes a file with a material and returns its id.
    pub fn create_material(
        &mut self,
        path: &Path,
        data: MaterialData,
    ) -> Result<AssetId, ProjectError> {
        write_json(path, &data)?;
        let meta = Meta {
            id: new_id(path),
            settings: ImportSettings::default(),
        };
        write_json(&assets::meta_path(path), &meta)?;
        self.insert_material(meta.id, path, data);
        self.remember(path, meta.id);
        Ok(meta.id)
    }

    /// Writes a prefab, clip, controller or preset and returns its id. The file may exist.
    pub fn write_asset(
        &mut self,
        path: &Path,
        contents: &impl Serialize,
    ) -> Result<AssetId, ProjectError> {
        write_json(path, contents)?;
        let id = match self.id_at(path) {
            Some(id) => id,
            None => {
                let meta = Meta {
                    id: new_id(path),
                    settings: ImportSettings::default(),
                };
                write_json(&assets::meta_path(path), &meta)?;
                meta.id
            }
        };
        self.import(path, id, ImportSettings::default());
        self.remember(path, id);
        Ok(id)
    }

    fn insert_material(&mut self, id: AssetId, path: &Path, data: MaterialData) {
        let name = path.file_stem().unwrap_or_default();
        let name = name.to_string_lossy().into_owned();
        let material = MaterialAsset::new(name, Some(path.to_owned()), data);
        self.materials.insert(id, Arc::new(material));
    }

    /// Notes that the library knows the file as it is now.
    fn remember(&mut self, path: &Path, id: AssetId) {
        let times = file_times(path);
        self.files.insert(path.to_owned(), FileState { id, times });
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
        let mut has_new_images = false;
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
            let mut meta = meta.unwrap_or_else(|| Meta {
                id: 0,
                settings: self.new_file_settings.for_file(&path),
            });
            if is_new {
                meta.id = new_id(&path);
                if let Err(error) = write_json(&meta_path, &meta) {
                    log::error!("{error}");
                }
            }
            used.insert(meta.id);
            has_new_images |= is_image(&path);
            self.import(&path, meta.id, meta.settings);
            self.remember(&path, meta.id);
        }
        let keep = |id: &AssetId| *id < FIRST_PROJECT_ID || used.contains(id);
        self.textures.retain(|id, _| keep(id));
        self.fonts.retain(|id, _| keep(id));
        self.input_actions.retain(|id, _| keep(id));
        self.models.retain(|id, _| keep(id));
        self.materials.retain(|id, _| keep(id));
        self.prefabs.retain(|id, _| keep(id));
        self.clips.retain(|id, _| keep(id));
        self.controllers.retain(|id, _| keep(id));
        self.sounds.retain(|id, _| keep(id));
        self.presets.retain(|id, _| keep(id));
        if has_new_images {
            // Models look for their images only when they are read.
            for model in self
                .models
                .values_mut()
                .filter(|model| model.lacks_images())
            {
                let (path, settings) = (model.path.clone(), model.settings.clone());
                *model = Arc::new(ModelAsset::new(model.id, path, settings));
            }
        }
    }

    fn import(&mut self, path: &Path, id: AssetId, settings: ImportSettings) {
        let result = if is_image(path) {
            TextureAsset::from_file(id, path.to_owned(), settings.texture.unwrap_or_default()).map(
                |texture| {
                    self.textures.insert(id, Arc::new(texture));
                },
            )
        } else if is_model(path) {
            let settings = settings.model.unwrap_or_default();
            let model = ModelAsset::new(id, path.to_owned(), settings);
            self.models.insert(id, Arc::new(model));
            Ok(())
        } else if is_material(path) {
            read_json::<MaterialData>(path)
                .map_err(|error| error.to_string())
                .map(|data| self.insert_material(id, path, data.unwrap_or_default()))
        } else if is_prefab(path) {
            static NEXT_VERSION: AtomicU64 = AtomicU64::new(1);
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            storage::read_to_string(path)
                .map_err(|error| error.to_string())
                .map(|text| {
                    let prefab = PrefabAsset {
                        id,
                        name: name.into_owned(),
                        path: path.to_owned(),
                        version: NEXT_VERSION.fetch_add(1, Ordering::Relaxed),
                        text,
                    };
                    self.prefabs.insert(id, Arc::new(prefab));
                })
        } else if is_clip(path) {
            read_json::<AnimationClip>(path)
                .map_err(|error| error.to_string())
                .map(|clip| {
                    let (name, clip) = (file_stem(path), clip.unwrap_or_default());
                    let clip = ClipAsset::new(name, Some(path.to_owned()), clip);
                    self.clips.insert(id, Arc::new(clip));
                })
        } else if is_controller(path) {
            read_json::<ControllerData>(path)
                .map_err(|error| error.to_string())
                .map(|data| {
                    let (name, data) = (file_stem(path), data.unwrap_or_default());
                    let controller = ControllerAsset::new(id, name, path.to_owned(), data);
                    self.controllers.insert(id, Arc::new(controller));
                })
        } else if is_audio(path) {
            let sound = AudioClipAsset::new(id, file_stem(path), path.to_owned());
            self.sounds.insert(id, Arc::new(sound));
            Ok(())
        } else if is_preset(path) {
            read_json::<PresetData>(path)
                .map_err(|error| error.to_string())
                .map(|data| {
                    let preset = PresetAsset {
                        id,
                        name: file_stem(path),
                        path: path.to_owned(),
                        data: data.unwrap_or_default(),
                    };
                    self.presets.insert(id, Arc::new(preset));
                })
        } else if is_input_actions(path) {
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            storage::read_to_string(path)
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
            let settings = settings.font.unwrap_or_default();
            storage::read(path)
                .map_err(|error| error.to_string())
                .and_then(|data| FontAsset::new(id, path, data, settings))
                .map(|font| {
                    self.fonts.insert(id, Arc::new(font));
                })
        };
        if let Err(error) = result {
            log::error!("could not import {}: {error}", path.display());
            self.textures.remove(&id);
            self.fonts.remove(&id);
            self.input_actions.remove(&id);
            self.materials.remove(&id);
            self.prefabs.remove(&id);
            self.clips.remove(&id);
            self.controllers.remove(&id);
            self.presets.remove(&id);
        }
    }
}

fn file_stem(path: &Path) -> String {
    let name = path.file_stem().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

fn file_times(path: &Path) -> FileTimes {
    [
        storage::modified(path),
        storage::modified(&assets::meta_path(path)),
    ]
}

fn find_files(folder: &Path, files: &mut BTreeMap<PathBuf, FileTimes>) {
    for path in storage::files_in(folder) {
        if is_asset(&path) {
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
    use std::{fs, sync::atomic::AtomicU32};

    use image::{Rgba, RgbaImage};

    use super::*;
    use crate::{SpriteData, SpriteMode, SpriteRect};

    #[test]
    fn fonts_remember_their_variants() {
        let folder = TestFolder::new();
        let path = folder.0.join("Title.ttf");
        fs::write(&path, crate::DEFAULT_FONT).unwrap();
        let mut library = AssetLibrary::open(folder.0.clone());
        let font = library.font_at(&path).unwrap();
        assert_eq!(font.settings, FontSettings::default());
        let settings = FontSettings {
            bold: Some(crate::INTER_BOLD),
            italic: None,
            fallbacks: vec![crate::INTER],
        };
        library.set_font_settings(&path, settings.clone()).unwrap();
        assert_eq!(library.font_at(&path).unwrap().settings, settings);
        let library = AssetLibrary::open(folder.0.clone());
        assert_eq!(library.font_at(&path).unwrap().settings, settings);
    }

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
