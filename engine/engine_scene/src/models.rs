//! Objects made from imported models.

use engine_assets::{AssetId, ModelAsset, ModelData, model::ModelNode};
use glam::{Mat4, Vec3};

use crate::{
    ObjectId, ObjectReference, Scene,
    animation::{ANIMATOR, Animator},
    assets::{Assets, AvatarReference, MaterialReference, MeshReference},
    components::{MeshRenderer, SkinnedMeshRenderer, Transform},
    physics::MeshCollider,
};

/// Creates the objects of a model below `parent`, and returns the one that contains all
/// others. Reads the file if necessary; the error says why that failed.
///
/// A model with animations or an avatar gets an Animator, which needs a controller to play
/// something.
///
/// Afterwards the objects are independent of the model, except for their meshes and
/// materials.
pub fn create(
    scene: &mut Scene,
    model: AssetId,
    parent: Option<ObjectId>,
) -> Result<ObjectId, String> {
    let assets = scene.world().resource::<Assets>().clone();
    let model = assets.model(model).ok_or("the model does not exist")?;
    let data = model.data().map_err(str::to_owned)?;

    // A model with one object at the top needs no additional one, unless that is a bone.
    let has_single_root = data.single_root().is_some();
    let root = scene.create(&model.name, parent);
    let mut ids = Vec::with_capacity(data.nodes.len());
    for node in &data.nodes {
        let id = if node.parent.is_none() && has_single_root {
            root
        } else {
            scene.create(
                &node.name,
                Some(node.parent.map_or(root, |index| ids[index])),
            )
        };
        scene.edit_component(id, |transform: &mut Transform| {
            *transform = Transform::from_matrix(Mat4::from_scale_rotation_translation(
                node.scale,
                node.rotation,
                node.position,
            ));
            // The matrix loses the sign of scales.
            if node.scale.min_element() < 0.0 {
                transform.scale = node.scale;
                transform.set_quaternion(node.rotation);
            }
        });
        ids.push(id);
    }
    for (node, id) in data.nodes.iter().zip(&ids) {
        add_renderer(scene, *id, model, data, node, &ids);
    }
    let is_person = scene
        .world()
        .resource::<Assets>()
        .avatar(model.id)
        .is_some();
    if !data.clips.is_empty() || is_person {
        scene.add_component(root, ANIMATOR);
        if is_person {
            let avatar = AvatarReference(model.id);
            scene.edit_component(root, |animator: &mut Animator| animator.avatar = avatar);
        }
    }
    Ok(root)
}

fn add_renderer(
    scene: &mut Scene,
    id: ObjectId,
    model: &ModelAsset,
    data: &ModelData,
    node: &ModelNode,
    ids: &[ObjectId],
) {
    let Some(mesh) = node.mesh.and_then(|index| data.meshes.get(index)) else {
        return;
    };
    let mesh = MeshReference {
        asset: model.id,
        mesh: mesh.id,
    };
    let material = |index: &Option<usize>| {
        let material = index.and_then(|index| data.materials.get(index));
        material.map_or_else(MaterialReference::default, |material| MaterialReference {
            asset: model.id,
            material: material.id,
        })
    };
    let materials = node.materials.iter().map(material).collect();
    let bones = node
        .bones
        .iter()
        .map(|bone| ObjectReference::new(Some(ids[*bone])));
    let bones: Vec<_> = bones.collect();
    let Some(entity) = scene.entity(id) else {
        return;
    };
    let Ok(mut entity) = scene.world_mut().get_entity_mut(entity) else {
        return;
    };
    if !bones.is_empty() {
        entity.insert(SkinnedMeshRenderer {
            mesh,
            materials,
            bones,
            ..Default::default()
        });
        return;
    }
    entity.insert(MeshRenderer {
        mesh,
        materials,
        ..Default::default()
    });
    if model.settings.generate_colliders {
        entity.insert(MeshCollider {
            mesh,
            ..Default::default()
        });
    }
}

/// The lines from the bones that move a mesh to those above them, in the world.
pub fn bone_lines(scene: &Scene, id: ObjectId) -> Vec<[Vec3; 2]> {
    let Some(renderer) = scene.component::<SkinnedMeshRenderer>(id) else {
        return Vec::new();
    };
    let position = |id| scene.world_matrix(id).w_axis.truncate();
    let bones: Vec<_> = renderer
        .bones
        .iter()
        .filter_map(|bone| bone.get())
        .collect();
    let lines = bones.iter().filter_map(|bone| {
        let parent = scene
            .parent(*bone)
            .filter(|parent| bones.contains(parent))?;
        Some([position(parent), position(*bone)])
    });
    lines.collect()
}

#[cfg(test)]
mod tests {
    use std::{fs, sync::Arc};

    use engine_assets::AssetLibrary;
    use glam::vec3;

    use super::*;
    use crate::{ComponentRegistry, meshes::mesh_of};

    /// A triangle that hangs on the upper one of two bones.
    const MODEL: &str = r#"{
        "asset": {"version": "2.0"},
        "scenes": [{"nodes": [0, 1]}],
        "nodes": [
            {"name": "Body", "mesh": 0, "skin": 0},
            {"name": "Lower", "children": [2]},
            {"name": "Upper", "translation": [0, 1, 0]}
        ],
        "skins": [{"joints": [2, 1]}],
        "meshes": [{"primitives": [
            {"attributes": {"POSITION": 0, "JOINTS_0": 1, "WEIGHTS_0": 2}}
        ]}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
                "min": [0, 0, 0], "max": [1, 1, 0]},
            {"bufferView": 1, "componentType": 5121, "count": 3, "type": "VEC4"},
            {"bufferView": 2, "componentType": 5121, "normalized": true, "count": 3,
                "type": "VEC4"}
        ],
        "bufferViews": [
            {"buffer": 0, "byteLength": 36},
            {"buffer": 0, "byteOffset": 36, "byteLength": 12},
            {"buffer": 0, "byteOffset": 48, "byteLength": 12}
        ],
        "buffers": [{"byteLength": 60, "uri": "body.bin"}]
    }"#;

    #[test]
    fn bones_move_a_mesh() {
        let folder = std::env::temp_dir().join(format!("engine_scene_{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let points: [f32; 9] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let mut data: Vec<u8> = points.iter().flat_map(|v| v.to_le_bytes()).collect();
        data.extend([0; 12]);
        data.extend([255, 0, 0, 0].repeat(3));
        fs::write(folder.join("body.bin"), data).unwrap();
        let path = folder.join("Hero.gltf");
        fs::write(&path, MODEL).unwrap();

        let registry = Arc::new(ComponentRegistry::with_engine_components());
        let mut scene = Scene::new(registry.clone());
        let library = AssetLibrary::open(folder.clone());
        let model = library.model_at(&path).unwrap().id;
        scene.world_mut().insert_resource(Assets::new(library));
        let root = create(&mut scene, model, None).unwrap();
        fs::remove_dir_all(&folder).unwrap();

        assert_eq!(scene.object(root).unwrap().name, "Hero");
        let [_, body, _, upper] = scene.descendants(Some(root))[..] else {
            panic!("wrong objects");
        };
        assert_eq!(bone_lines(&scene, body), [[Vec3::ZERO, Vec3::Y]]);
        // The mesh follows the bone, not its own object.
        scene.edit_component(body, |t: &mut Transform| t.position.x = 50.0);
        scene.edit_component(upper, |t: &mut Transform| t.rotation.y = 180.0);
        let mesh = mesh_of(&scene, body).unwrap();
        // The bind poses are missing, so the mesh is relative to the bone.
        let positions = mesh.positions();
        assert!(
            positions
                .iter()
                .any(|p| p.abs_diff_eq(vec3(1.0, 1.0, 0.0), 1e-4))
        );
        let sphere = mesh.sphere();
        for position in positions {
            assert!(position.distance(sphere.center) <= sphere.radius + 1e-4);
        }

        // Copies are connected to the copies of the bones.
        let copy = scene.copy(root).unwrap();
        let copied = scene.paste(&copy, None).unwrap();
        let body = scene.descendants(Some(copied))[1];
        let renderer = scene.component::<SkinnedMeshRenderer>(body).unwrap();
        let bone = renderer.bones[0].get().unwrap();
        assert!(scene.descendants(Some(copied)).contains(&bone));

        let snapshot = scene.snapshot();
        let mut restored = Scene::new(registry);
        restored.restore(&snapshot);
        assert_eq!(
            restored.component::<SkinnedMeshRenderer>(body),
            Some(renderer)
        );
    }
}
