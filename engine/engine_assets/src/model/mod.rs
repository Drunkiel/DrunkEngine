//! Reads 3D models from files made by other programs.
//!
//! All formats are converted to the coordinates of the engine: left-handed, Y up, Z
//! forward, one unit is one meter. For this, X is mirrored, as Unity does it.

mod build;
mod fbx;
mod gltf;
mod stl;

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Component, Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

use engine_project::storage;
use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::{
    AssetId, MaterialAsset, TextureAsset,
    animation::{
        AnimationClip, AnimationType, Avatar, AvatarSettings, BoneTrack, ClipAsset, MissingBones,
        RootSettings, avatar_of,
    },
    mesh::{MeshAsset, MeshData, Sphere},
};
use build::RawMesh;

/// The formats that can be imported, by the extensions of their files.
pub const MODEL_EXTENSIONS: [&str; 5] = ["glb", "gltf", "fbx", "obj", "stl"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelNormals {
    /// Those in the file, or calculated ones where there are none.
    #[default]
    Import,
    Calculate,
}

/// How a model is imported.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelSettings {
    /// Multiplies all lengths, for files in other units.
    pub scale: f32,
    pub normals: ModelNormals,
    /// Edges with a larger angle in degrees stay sharp when normals are calculated.
    pub smoothing_angle: f32,
    /// New objects made from the model get mesh colliders.
    pub generate_colliders: bool,
    /// Materials that are used in place of those in the file, by the name of these.
    pub materials: BTreeMap<String, AssetId>,
    /// The names of the animation clips that start again at their end.
    pub looped_clips: BTreeSet<String>,
    pub animation_type: AnimationType,
    /// The name of the object that carries the movement of a model that is not a person.
    /// Empty for none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub root_node: String,
    pub avatar: AvatarSettings,
    /// What the clips do with the movement of the whole character, by their names.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub root_motion: BTreeMap<String, RootSettings>,
}

impl Default for ModelSettings {
    fn default() -> Self {
        Self {
            scale: 1.0,
            normals: ModelNormals::Import,
            smoothing_angle: 60.0,
            generate_colliders: false,
            materials: BTreeMap::new(),
            looped_clips: BTreeSet::new(),
            animation_type: AnimationType::Generic,
            root_node: String::new(),
            avatar: AvatarSettings::default(),
            root_motion: BTreeMap::new(),
        }
    }
}

/// A file with a model. Its contents are read when they are first needed. It never
/// changes: when the file or the settings do, the library makes a new one.
#[derive(Debug)]
pub struct ModelAsset {
    pub id: AssetId,
    /// Different for every model that was ever made. For caches.
    pub version: u64,
    /// The file name without its extension.
    pub name: String,
    pub path: PathBuf,
    pub settings: ModelSettings,
    data: OnceLock<Result<ModelData, String>>,
    avatar: OnceLock<Result<Arc<Avatar>, MissingBones>>,
}

impl ModelAsset {
    pub(crate) fn new(id: AssetId, path: PathBuf, settings: ModelSettings) -> Self {
        static NEXT_VERSION: AtomicU64 = AtomicU64::new(1);
        let name = path.file_stem().unwrap_or_default();
        Self {
            id,
            version: NEXT_VERSION.fetch_add(1, Ordering::Relaxed),
            name: name.to_string_lossy().into_owned(),
            path,
            settings,
            data: OnceLock::new(),
            avatar: OnceLock::new(),
        }
    }

    /// What is in the file. Reads it if that has not happened yet.
    pub fn data(&self) -> Result<&ModelData, &str> {
        let data = self.data.get_or_init(|| {
            let result = ModelData::read(&self.path, self.id, &self.settings);
            if let Err(error) = &result {
                log::error!("could not import {}: {error}", self.path.display());
            }
            result
        });
        data.as_ref().map_err(String::as_str)
    }

    /// The person that is made from the bones of this file, without looking at the avatar of
    /// another model. `None` if the file cannot be read.
    pub fn own_avatar(&self) -> Option<Result<&Arc<Avatar>, &MissingBones>> {
        let data = self.data().ok()?;
        let avatar = self
            .avatar
            .get_or_init(|| avatar_of(data, data.paths(), &self.settings.avatar).map(Arc::new));
        Some(avatar.as_ref())
    }

    /// What is in the file, if it was read already.
    pub fn loaded(&self) -> Option<&ModelData> {
        self.data.get()?.as_ref().ok()
    }

    /// Whether images were missing when the file was read. They may exist now.
    pub(crate) fn lacks_images(&self) -> bool {
        self.loaded().is_some_and(|data| {
            let mut images = data.images.iter();
            images.any(|image| matches!(image.source, ImageSource::Missing(_)))
        })
    }

    pub fn mesh(&self, id: u32) -> Option<&Arc<MeshAsset>> {
        let data = self.data().ok()?;
        let mesh = data.meshes.iter().find(|mesh| mesh.id == id)?;
        Some(&mesh.asset)
    }

    pub fn material(&self, id: u32) -> Option<&Arc<MaterialAsset>> {
        let data = self.data().ok()?;
        let material = data.materials.iter().find(|material| material.id == id)?;
        Some(&material.asset)
    }
}

impl ModelAsset {
    /// Reads the file if necessary, like [`mesh`](Self::mesh).
    pub fn clip(&self, id: u32) -> Option<&Arc<ClipAsset>> {
        let data = self.data().ok()?;
        let clip = data.clips.iter().find(|clip| clip.id == id)?;
        Some(&clip.asset)
    }
}

/// The contents of a model.
#[derive(Debug, Default)]
pub struct ModelData {
    /// Parents come before their children.
    pub nodes: Vec<ModelNode>,
    pub meshes: Vec<ModelMesh>,
    pub materials: Vec<ModelMaterial>,
    pub images: Vec<ModelImage>,
    pub clips: Vec<ModelClip>,
}

/// An object in a model.
#[derive(Clone, Debug, Default)]
pub struct ModelNode {
    pub name: String,
    /// Its position in [`ModelData::nodes`].
    pub parent: Option<usize>,
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
    /// Its position in [`ModelData::meshes`].
    pub mesh: Option<usize>,
    /// For each part of the mesh, the position in [`ModelData::materials`].
    pub materials: Vec<Option<usize>>,
    /// The nodes that move the mesh, if it has a skin, in the order of its bind poses.
    pub bones: Vec<usize>,
    pub is_bone: bool,
}

/// Ids are made from the names, so that references to a mesh or a material survive when
/// the file is exported again.
#[derive(Clone, Debug)]
pub struct ModelMesh {
    pub id: u32,
    pub asset: Arc<MeshAsset>,
}

#[derive(Clone, Debug)]
pub struct ModelMaterial {
    pub id: u32,
    pub asset: Arc<MaterialAsset>,
}

#[derive(Clone, Debug)]
pub struct ModelClip {
    pub id: u32,
    pub asset: Arc<ClipAsset>,
}

#[derive(Debug)]
pub struct ModelImage {
    pub id: u32,
    pub name: String,
    pub source: ImageSource,
}

#[derive(Debug)]
pub enum ImageSource {
    Embedded(Arc<TextureAsset>),
    File(PathBuf),
    /// The path in the model.
    Missing(String),
}

/// What the readers of the formats return.
#[derive(Default)]
struct RawModel {
    nodes: Vec<ModelNode>,
    meshes: Vec<(String, RawMesh)>,
    materials: Vec<(String, RawMaterial)>,
    images: Vec<RawImage>,
    clips: Vec<RawClip>,
}

/// An animation as in a file.
struct RawClip {
    name: String,
    frame_rate: f32,
    /// The position of the node that moves, and how. The paths are not set.
    tracks: Vec<(usize, BoneTrack)>,
}

/// Its maps are positions in [`RawModel::images`], in the order of
/// [`MaterialData::maps`](crate::MaterialData::maps).
#[derive(Default)]
struct RawMaterial {
    data: crate::MaterialData,
    maps: [Option<usize>; 6],
}

enum RawImage {
    Embedded {
        name: String,
        bytes: Vec<u8>,
    },
    /// Paths in the order in which they should be tried.
    File(Vec<String>),
}

impl RawImage {
    fn name(&self) -> String {
        match self {
            Self::Embedded { name, .. } => name.clone(),
            Self::File(paths) => {
                let path = paths.first().map_or("", String::as_str);
                file_name(path).to_owned()
            }
        }
    }
}

/// Also for paths that were written on Windows.
fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Movements that are not straight lines are read at this many times per second.
const SAMPLE_RATE: f32 = 30.0;

impl ModelData {
    fn read(path: &Path, id: AssetId, settings: &ModelSettings) -> Result<Self, String> {
        let extension = path.extension().unwrap_or_default().to_string_lossy();
        // The libraries check what they read, but a broken file must not end the editor.
        let result = catch_unwind(AssertUnwindSafe(|| {
            let raw = match extension.to_ascii_lowercase().as_str() {
                "glb" | "gltf" => gltf::read(path)?,
                "stl" => stl::read(path)?,
                _ => fbx::read(path)?,
            };
            Ok(Self::build(raw, path, id, settings))
        }));
        result.unwrap_or_else(|_| Err("the file is damaged".to_owned()))
    }

    fn build(raw: RawModel, path: &Path, id: AssetId, settings: &ModelSettings) -> Self {
        let scale = if settings.scale.is_finite() && settings.scale > 0.0 {
            settings.scale
        } else {
            1.0
        };
        let mut ids = UniqueIds::default();
        let meshes = raw.meshes.into_iter().map(|(name, mesh)| {
            let data = mesh.build(scale, settings);
            ModelMesh {
                id: ids.next(&name),
                asset: Arc::new(MeshAsset::new(name, data)),
            }
        });
        let meshes = meshes.collect();

        let mut ids = UniqueIds::default();
        let images = raw.images.into_iter().map(|image| {
            let name = image.name();
            let id = ids.next(&name);
            let source = find_image(image, path);
            ModelImage { id, name, source }
        });
        let images: Vec<ModelImage> = images.collect();

        let mut ids = UniqueIds::default();
        let materials = raw.materials.into_iter().map(|(name, material)| {
            let mut data = material.data;
            for (map, image) in data.maps_mut().into_iter().zip(material.maps) {
                if let Some(image) = image.and_then(|index| images.get(index)) {
                    map.asset = id;
                    map.image = image.id;
                }
            }
            ModelMaterial {
                id: ids.next(&name),
                asset: Arc::new(MaterialAsset::new(name, None, data)),
            }
        });
        let materials = materials.collect();

        let mut nodes = raw.nodes;
        for node in &mut nodes {
            node.position *= scale;
        }
        let mut ids = UniqueIds::default();
        let clips = raw.clips.into_iter().map(|raw| {
            let bones = raw.tracks.into_iter().map(|(node, mut track)| {
                track.path = path_of(&nodes, node);
                track.positions.values.iter_mut().for_each(|p| *p *= scale);
                track
            });
            let clip = AnimationClip {
                frame_rate: raw.frame_rate,
                loop_time: settings.looped_clips.contains(&raw.name),
                model: id,
                root: settings
                    .root_motion
                    .get(&raw.name)
                    .copied()
                    .unwrap_or_default(),
                bones: bones.collect(),
                ..AnimationClip::default()
            };
            ModelClip {
                id: ids.next(&raw.name),
                asset: Arc::new(ClipAsset::new(raw.name, None, clip)),
            }
        });
        let clips = clips.collect();
        Self {
            clips,
            nodes,
            meshes,
            materials,
            images,
        }
    }

    /// The only object at the top, which then stands for the whole model. `None` if there
    /// are several, or if it is a bone or may be one.
    pub fn single_root(&self) -> Option<usize> {
        single_root(&self.nodes)
    }

    /// The names of the objects from the one that contains the model to each node.
    pub fn paths(&self) -> Vec<String> {
        let nodes = 0..self.nodes.len();
        nodes.map(|node| path_of(&self.nodes, node)).collect()
    }

    pub fn image(&self, id: u32) -> Option<&ModelImage> {
        self.images.iter().find(|image| image.id == id)
    }

    /// From the space of a node to that of the model.
    pub fn node_matrix(&self, index: usize) -> Mat4 {
        let node = &self.nodes[index];
        let own = Mat4::from_scale_rotation_translation(node.scale, node.rotation, node.position);
        node.parent
            .map_or(own, |parent| self.node_matrix(parent) * own)
    }

    /// For each mesh that a node shows, the matrices to place it: that of the node, and
    /// those of its bones.
    pub fn placed_meshes(&self) -> impl Iterator<Item = (&ModelNode, &MeshData, Mat4, Vec<Mat4>)> {
        self.meshes_in_pose(|node| self.node_matrix(node))
    }

    /// Like [`placed_meshes`](Self::placed_meshes), with other matrices for the nodes.
    pub fn meshes_in_pose(
        &self,
        matrix: impl Fn(usize) -> Mat4,
    ) -> impl Iterator<Item = (&ModelNode, &MeshData, Mat4, Vec<Mat4>)> {
        self.nodes
            .iter()
            .enumerate()
            .filter_map(move |(index, node)| {
                let mesh = &self.meshes[node.mesh?].asset.data;
                let bones = node.bones.iter().map(|bone| matrix(*bone));
                Some((node, mesh, matrix(index), bones.collect()))
            })
    }

    /// A sphere around everything.
    pub fn sphere(&self) -> Sphere {
        let spheres = self
            .placed_meshes()
            .map(|(_, mesh, matrix, bones)| mesh_sphere(mesh, matrix, &bones).unwrap_or_default());
        spheres.reduce(join).unwrap_or_default()
    }

    /// The width, height and depth of everything together. Models without meshes have none.
    pub fn size(&self) -> Option<Vec3> {
        let corners = self
            .placed_meshes()
            .flat_map(|(_, mesh, matrix, _)| mesh.bounding_box(matrix));
        let start = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        let (min, max) = corners.fold(start, |(min, max), point| (min.min(point), max.max(point)));
        (min.x <= max.x).then(|| max - min)
    }

    pub fn triangle_count(&self) -> usize {
        let meshes = self.nodes.iter().filter_map(|node| node.mesh);
        meshes
            .map(|mesh| self.meshes[mesh].asset.data.indices.len() / 3)
            .sum()
    }
}

fn single_root(nodes: &[ModelNode]) -> Option<usize> {
    let mut roots = nodes.iter().enumerate().filter(|(_, n)| n.parent.is_none());
    let (index, root) = roots.next()?;
    // Files that only contain animations do not know which objects are bones.
    let has_meshes = nodes.iter().any(|node| node.mesh.is_some());
    (roots.next().is_none() && !root.is_bone && has_meshes).then_some(index)
}

/// The names of the objects from the one that contains the model to a node.
fn path_of(nodes: &[ModelNode], node: usize) -> String {
    let root = single_root(nodes);
    let mut names = Vec::new();
    let mut current = Some(node).filter(|index| Some(*index) != root);
    while let Some(index) = current {
        names.push(nodes[index].name.as_str());
        current = nodes[index].parent.filter(|index| Some(*index) != root);
    }
    names.reverse();
    names.join("/")
}

/// A sphere around a mesh in the world. `bones` are the matrices of its bones.
pub fn mesh_sphere(mesh: &MeshData, matrix: Mat4, bones: &[Mat4]) -> Option<Sphere> {
    match &mesh.skin {
        Some(skin) if !bones.is_empty() => {
            let spheres = skin.bone_spheres.iter().zip(bones);
            spheres
                .filter_map(|(sphere, bone)| Some((*sphere)?.transformed(*bone)))
                .reduce(join)
        }
        _ => Some(mesh.sphere().transformed(matrix)),
    }
}

/// The smallest sphere around two others.
fn join(a: Sphere, b: Sphere) -> Sphere {
    let distance = a.center.distance(b.center);
    if distance + b.radius <= a.radius {
        return a;
    }
    if distance + a.radius <= b.radius {
        return b;
    }
    let radius = (distance + a.radius + b.radius) * 0.5;
    let part = (radius - a.radius) / distance.max(f32::MIN_POSITIVE);
    Sphere {
        center: a.center.lerp(b.center, part),
        radius,
    }
}

/// Makes ids from names, and different ones if a name occurs more than once.
#[derive(Default)]
struct UniqueIds(HashMap<u32, ()>);

impl UniqueIds {
    fn next(&mut self, name: &str) -> u32 {
        // FNV-1a. The result is stored in scenes, so it must never change.
        let hash = |bytes: &[u8]| {
            let hash = bytes.iter().fold(0x811c_9dc5_u32, |hash, byte| {
                (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193)
            });
            hash.max(1)
        };
        let mut id = hash(name.as_bytes());
        let mut number = 1;
        while self.0.insert(id, ()).is_some() {
            id = hash(format!("{name}#{number}").as_bytes());
            number += 1;
        }
        id
    }
}

fn find_image(image: RawImage, model: &Path) -> ImageSource {
    let paths = match image {
        RawImage::Embedded { name, bytes } => {
            return match TextureAsset::embedded(name.clone(), bytes) {
                Ok(texture) => ImageSource::Embedded(Arc::new(texture)),
                Err(error) => {
                    log::error!(
                        "could not read the image {name} in {}: {error}",
                        model.display()
                    );
                    ImageSource::Missing(name)
                }
            };
        }
        RawImage::File(paths) => paths,
    };
    let folder = model.parent().unwrap_or(Path::new(""));
    let mut candidates: Vec<PathBuf> = Vec::new();
    for path in &paths {
        // Absolute paths are those on the computer where the model was made.
        candidates.push(folder.join(path.replace('\\', "/")));
    }
    for path in &paths {
        let name = file_name(path);
        for place in ["", "textures", "Textures", "../textures", "../Textures"] {
            candidates.push(folder.join(place).join(name));
        }
    }
    let found = candidates.into_iter().find(|path| storage::is_file(path));
    match found {
        Some(path) => ImageSource::File(normalized(&path)),
        None => {
            let path = paths.into_iter().next().unwrap_or_default();
            log::warn!(
                "{} uses the image {path}, which was not found",
                model.display()
            );
            ImageSource::Missing(path)
        }
    }
}

/// Without `.` and `..`, so that paths can be compared.
fn normalized(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            part => result.push(part),
        }
    }
    result
}

fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    storage::read(path).map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests;
