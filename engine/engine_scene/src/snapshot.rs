use std::{collections::BTreeMap, path::Path, sync::Arc};

use bevy_ecs::{archetype::ArchetypeId, change_detection::Tick, entity::hash_map::EntityHashMap};

use engine_project::{ProjectError, storage, write_json};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    ObjectId, ScriptData,
    mesh::{BUILTIN_MESHES, PrimitiveMesh},
    prefabs::{Instance, PrefabLink, Prefabs},
};

/// 2 added scripts, 3 layers, 4 meshes in models, 5 prefabs.
const FORMAT_VERSION: u32 = 5;

/// A copy of the contents of a scene.
///
/// Snapshots made with the same [`SnapshotCache`] share the objects that are the
/// same, so that many of them need little memory.
#[derive(Clone, Debug)]
pub struct SceneSnapshot {
    /// Parents come before their children, and siblings in their order.
    pub(crate) objects: Vec<Arc<ObjectData>>,
    /// The prefabs as they were at that time.
    pub(crate) prefabs: Prefabs,
}

impl PartialEq for SceneSnapshot {
    fn eq(&self, other: &Self) -> bool {
        let is_same = |(a, b): (&Arc<ObjectData>, &Arc<ObjectData>)| Arc::ptr_eq(a, b) || a == b;
        self.objects.len() == other.objects.len()
            && self.objects.iter().zip(&other.objects).all(is_same)
    }
}

/// Remembers the objects of the last snapshot, see
/// [`Scene::snapshot_changes`](crate::Scene::snapshot_changes).
#[derive(Default)]
pub struct SnapshotCache(pub(crate) EntityHashMap<CachedObject>);

pub(crate) struct CachedObject {
    pub data: Arc<ObjectData>,
    pub time: Tick,
    /// Changes when a component is added or removed.
    pub archetype: ArchetypeId,
}

/// The contents of a file with a scene or a prefab. Of objects that come from a prefab, it
/// holds only what is different there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SceneFile {
    format_version: u32,
    /// Parents come before their children, and siblings in their order.
    pub(crate) objects: Vec<Arc<ObjectData>>,
}

impl SceneFile {
    pub(crate) fn new(objects: Vec<Arc<ObjectData>>) -> Self {
        Self {
            format_version: FORMAT_VERSION,
            objects,
        }
    }

    pub fn read(path: &Path) -> Result<Self, ProjectError> {
        let text = storage::read_to_string(path).map_err(|source| ProjectError::Io {
            path: path.to_owned(),
            source,
        })?;
        Self::parse(path, &text)
    }

    /// `path` is only for errors.
    pub(crate) fn parse(path: &Path, text: &str) -> Result<Self, ProjectError> {
        /// Read first, because other fields may differ between versions.
        #[derive(Deserialize)]
        struct Header {
            format_version: u32,
        }
        let invalid = |source| ProjectError::Json {
            path: path.to_owned(),
            source,
        };
        let header: Header = serde_json::from_str(text).map_err(invalid)?;
        if header.format_version > FORMAT_VERSION {
            return Err(ProjectError::UnsupportedVersion {
                found: header.format_version,
                supported: FORMAT_VERSION,
            });
        }
        let mut file: Self = serde_json::from_str(text).map_err(invalid)?;
        if header.format_version < 4 {
            file.update_meshes();
        }
        file.format_version = FORMAT_VERSION;
        Ok(file)
    }

    /// Meshes were stored as the name of a mesh of the engine.
    fn update_meshes(&mut self) {
        for object in &mut self.objects {
            for id in ["engine.mesh_renderer", "engine.mesh_collider"] {
                let object = Arc::make_mut(object);
                let mesh = object
                    .components
                    .get_mut(id)
                    .and_then(|c| c.get_mut("mesh"));
                if let Some(value) = mesh
                    && let Some(name) = value.as_str()
                    && let Some(mesh) = PrimitiveMesh::ALL.iter().find(|m| m.name() == name)
                {
                    *value = json!({ "asset": BUILTIN_MESHES, "mesh": mesh.id() });
                }
            }
        }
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
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) layer: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) parent: Option<ObjectId>,
    /// By the id of the component.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) components: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) scripts: Vec<ScriptData>,
    /// The object and everything below it come from a prefab. Only in files, and in scenes
    /// for prefabs that are missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) prefab: Option<Arc<Instance>>,
    /// The place among its siblings, for objects below one that comes from a prefab. Only in
    /// files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) index: Option<usize>,
    /// Never in files.
    #[serde(skip)]
    pub(crate) link: Option<PrefabLink>,
}

fn is_default(layer: &u8) -> bool {
    *layer == 0
}

fn active_by_default() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ComponentRegistry, Scene, components::MeshRenderer, physics::MeshCollider};

    #[test]
    fn old_scenes_keep_their_meshes() {
        let path = std::env::temp_dir().join(format!("old_{}.scene", std::process::id()));
        let text = r#"{"format_version": 3, "objects": [{"id": 1, "name": "Ball", "components": {
            "engine.mesh_renderer": {"mesh": "Sphere", "color": {"r": 1.0, "g": 0.5, "b": 0.0,
                "a": 1.0}},
            "engine.mesh_collider": {"mesh": "Plane"}
        }}]}"#;
        std::fs::write(&path, text).unwrap();
        let file = SceneFile::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let mut scene = Scene::new(Arc::new(ComponentRegistry::with_engine_components()));
        scene.load(&file);
        let ball = scene.descendants(None)[0];
        let renderer = scene.component::<MeshRenderer>(ball).unwrap();
        assert_eq!(renderer.mesh, PrimitiveMesh::Sphere.into());
        assert_eq!(renderer.color.g, 0.5);
        assert!(renderer.cast_shadows);
        let collider = scene.component::<MeshCollider>(ball).unwrap();
        assert_eq!(collider.mesh, PrimitiveMesh::Plane.into());
        assert_eq!(scene.to_file().format_version, FORMAT_VERSION);
    }
}
