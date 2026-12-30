//! The meshes that objects show, with or without bones.

use std::sync::Arc;

use bevy_ecs::{entity::Entity, world::World};
use engine_assets::{
    mesh::{MeshAsset, SkinVertex, Sphere},
    model::mesh_sphere,
};
use glam::{Mat4, Vec3};

use crate::{
    ObjectId, ObjectReference, Scene,
    assets::{Assets, MaterialReference, MeshReference},
    components::{Color, MeshRenderer, SkinnedMeshRenderer},
};

/// The fields that both kinds of renderers have.
#[derive(Clone, Copy, Debug)]
pub struct RendererView<'a> {
    pub mesh: MeshReference,
    pub materials: &'a [MaterialReference],
    pub color: Color,
    pub cast_shadows: bool,
    pub receive_shadows: bool,
    pub bones: &'a [ObjectReference],
}

impl<'a> From<&'a MeshRenderer> for RendererView<'a> {
    fn from(renderer: &'a MeshRenderer) -> Self {
        Self {
            mesh: renderer.mesh,
            materials: &renderer.materials,
            color: renderer.color,
            cast_shadows: renderer.cast_shadows,
            receive_shadows: renderer.receive_shadows,
            bones: &[],
        }
    }
}

impl<'a> From<&'a SkinnedMeshRenderer> for RendererView<'a> {
    fn from(renderer: &'a SkinnedMeshRenderer) -> Self {
        Self {
            mesh: renderer.mesh,
            materials: &renderer.materials,
            color: renderer.color,
            cast_shadows: renderer.cast_shadows,
            receive_shadows: renderer.receive_shadows,
            bones: &renderer.bones,
        }
    }
}

/// The renderer of an object, whatever its kind is.
pub fn renderer_of(world: &World, entity: Entity) -> Option<RendererView<'_>> {
    world
        .get::<MeshRenderer>(entity)
        .map(RendererView::from)
        .or_else(|| Some(world.get::<SkinnedMeshRenderer>(entity)?.into()))
}

/// The materials of an object with a mesh, one for each of its parts.
pub fn materials_of(scene: &Scene, id: ObjectId) -> Vec<MaterialReference> {
    let world = scene.world();
    let renderer = scene
        .entity(id)
        .and_then(|entity| renderer_of(world, entity));
    let Some(renderer) = renderer else {
        return Vec::new();
    };
    let mesh = renderer.mesh.get(world.resource::<Assets>());
    let count = mesh.map_or(0, |mesh| mesh.data.sub_meshes.len());
    let mut materials = renderer.materials.to_vec();
    materials.resize(count, MaterialReference::default());
    materials
}

/// Gives a part of the mesh of an object another material. Returns whether the object has
/// a mesh.
pub fn set_material(
    scene: &mut Scene,
    id: ObjectId,
    part: usize,
    material: MaterialReference,
) -> bool {
    let set = |materials: &mut Vec<MaterialReference>| {
        if materials.len() <= part {
            materials.resize(part + 1, MaterialReference::default());
        }
        materials[part] = material;
    };
    if scene.component::<MeshRenderer>(id).is_some() {
        scene.edit_component(id, |renderer: &mut MeshRenderer| {
            set(&mut renderer.materials)
        });
    } else if scene.component::<SkinnedMeshRenderer>(id).is_some() {
        scene.edit_component(id, |renderer: &mut SkinnedMeshRenderer| {
            set(&mut renderer.materials)
        });
    } else {
        return false;
    }
    true
}

/// A mesh where an object shows it.
pub struct PlacedMesh {
    pub mesh: Arc<MeshAsset>,
    pub matrix: Mat4,
    /// Empty if no bones move the mesh.
    pub bones: Vec<Mat4>,
}

/// The mesh of an object with the world matrix `matrix`.
pub fn placed_mesh(scene: &Scene, entity: Entity, matrix: Mat4) -> Option<PlacedMesh> {
    let world = scene.world();
    let renderer = renderer_of(world, entity)?;
    let mesh = renderer.mesh.get(world.resource::<Assets>())?.clone();
    let bone = |bone: &ObjectReference| bone.get().map_or(matrix, |id| scene.world_matrix(id));
    let has_bones = mesh.data.skin.is_some() && !renderer.bones.is_empty();
    let bones = if has_bones { renderer.bones } else { &[] };
    Some(PlacedMesh {
        bones: bones.iter().map(bone).collect(),
        mesh,
        matrix,
    })
}

/// As [`placed_mesh`], for an object that is not known as an entity.
pub fn mesh_of(scene: &Scene, id: ObjectId) -> Option<PlacedMesh> {
    placed_mesh(scene, scene.entity(id)?, scene.world_matrix(id))
}

impl PlacedMesh {
    pub fn sphere(&self) -> Sphere {
        mesh_sphere(&self.mesh.data, self.matrix, &self.bones).unwrap_or(Sphere {
            center: self.matrix.w_axis.truncate(),
            radius: 0.0,
        })
    }

    /// The corners of a box around the mesh. It has the rotation of the object if there
    /// are no bones.
    pub fn bounding_box(&self) -> [Vec3; 8] {
        let skin = self.mesh.data.skin.as_ref();
        let Some(skin) = skin.filter(|_| !self.bones.is_empty()) else {
            return self.mesh.data.bounding_box(self.matrix);
        };
        // A box around what each bone moves fits much closer than one around everything.
        let spheres = skin.bone_spheres.iter().zip(&self.bones);
        let spheres = spheres.filter_map(|(sphere, bone)| Some((*sphere)?.transformed(*bone)));
        let start = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        let (min, max) = spheres.fold(start, |(min, max), sphere| {
            let radius = Vec3::splat(sphere.radius);
            (
                min.min(sphere.center - radius),
                max.max(sphere.center + radius),
            )
        });
        if min.x > max.x {
            return [self.matrix.w_axis.truncate(); 8];
        }
        std::array::from_fn(|i| {
            let side = |bit: usize, axis: usize| if i & bit == 0 { min[axis] } else { max[axis] };
            Vec3::new(side(1, 0), side(2, 1), side(4, 2))
        })
    }

    /// The positions of all vertices in the world.
    pub fn positions(&self) -> Vec<Vec3> {
        let data = &self.mesh.data;
        let place = |matrix: Mat4, position| matrix.transform_point3(position);
        let vertices = data.vertices.iter().map(|vertex| vertex.position);
        let Some(skin) = data.skin.as_ref().filter(|_| !self.bones.is_empty()) else {
            return vertices.map(|v| place(self.matrix, v)).collect();
        };
        let poses = self.bones.iter().zip(&skin.bind_poses);
        let bones: Vec<Mat4> = poses.map(|(bone, pose)| *bone * *pose).collect();
        vertices
            .zip(&skin.vertices)
            .map(|(position, vertex)| place(skin_matrix(vertex, &bones), position))
            .collect()
    }
}

/// The matrix that moves a vertex, as the shader calculates it.
fn skin_matrix(vertex: &SkinVertex, bones: &[Mat4]) -> Mat4 {
    let parts = vertex.bones.into_iter().zip(vertex.weights);
    parts.fold(Mat4::ZERO, |sum, (bone, weight)| {
        let matrix = bones.get(usize::from(bone)).copied();
        sum + matrix.unwrap_or(Mat4::IDENTITY) * weight
    })
}
