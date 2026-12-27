//! The objects offered in the GameObject menu.

use glam::vec3;

use crate::{
    ObjectId, Scene,
    components::{Camera, DirectionalLight, MeshRenderer, Transform},
    mesh::PrimitiveMesh,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectTemplate {
    Empty,
    Mesh(PrimitiveMesh),
    Camera,
    DirectionalLight,
}

impl ObjectTemplate {
    pub fn name(self) -> &'static str {
        match self {
            Self::Empty => "GameObject",
            Self::Mesh(PrimitiveMesh::Cube) => "Cube",
            Self::Mesh(PrimitiveMesh::Sphere) => "Sphere",
            Self::Mesh(PrimitiveMesh::Capsule) => "Capsule",
            Self::Mesh(PrimitiveMesh::Cylinder) => "Cylinder",
            Self::Mesh(PrimitiveMesh::Plane) => "Plane",
            Self::Mesh(PrimitiveMesh::Quad) => "Quad",
            Self::Camera => "Camera",
            Self::DirectionalLight => "Directional Light",
        }
    }

    /// Creates the object as the last child of `parent`.
    pub fn create(self, scene: &mut Scene, parent: Option<ObjectId>) -> ObjectId {
        let id = scene.create(self.name(), parent);
        if let Some(entity) = scene.entity(id)
            && let Ok(mut entity) = scene.world_mut().get_entity_mut(entity)
        {
            match self {
                Self::Empty => {}
                Self::Mesh(mesh) => {
                    entity.insert(MeshRenderer {
                        mesh,
                        ..Default::default()
                    });
                }
                Self::Camera => {
                    entity.insert(Camera::default());
                }
                Self::DirectionalLight => {
                    entity.insert((
                        DirectionalLight::default(),
                        Transform {
                            rotation: vec3(50.0, -30.0, 0.0),
                            ..Transform::from_position(vec3(0.0, 3.0, 0.0))
                        },
                    ));
                }
            }
        }
        id
    }
}

/// Fills an empty scene with a camera and a light.
pub fn default_scene(scene: &mut Scene) {
    let camera = ObjectTemplate::Camera.create(scene, None);
    scene.set_name(camera, "Main Camera");
    scene.edit_component(camera, |transform: &mut Transform| {
        transform.position = vec3(0.0, 1.0, -10.0);
    });
    ObjectTemplate::DirectionalLight.create(scene, None);
}
