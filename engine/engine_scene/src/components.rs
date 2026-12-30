//! Components of the engine.

use bevy_ecs::{
    component::Component, entity::Entity, hierarchy::ChildOf, resource::Resource, world::World,
};
use bevy_reflect::{Reflect, std_traits::ReflectDefault};
use glam::camera::lh::proj::directx::{orthographic, perspective};
use glam::{EulerRot, Mat4, Quat, Vec3};

use crate::{
    ObjectReference,
    assets::{ImageReference, MaterialReference, MeshReference},
};

/// Attribute of [`Color`] fields that can be transparent. The Inspector does not offer
/// it for others, because it has no effect on them.
#[derive(Clone, Copy, Debug, Reflect)]
pub struct WithAlpha;

/// An sRGB color, as shown in color pickers. Every channel is from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    /// 0 is invisible, 1 is opaque. Used only by sprites and the user interface.
    pub a: f32,
}

impl Color {
    pub const WHITE: Self = Self::new(1.0, 1.0, 1.0);

    pub const fn new(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    pub const fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    /// Multiplies every channel.
    pub fn tinted(self, other: Self) -> Self {
        Self {
            r: self.r * other.r,
            g: self.g * other.g,
            b: self.b * other.b,
            a: self.a * other.a,
        }
    }

    /// This color for 0, `other` for 1, and those in between.
    pub fn lerp(self, other: Self, part: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * part;
        Self {
            r: mix(self.r, other.r),
            g: mix(self.g, other.g),
            b: mix(self.b, other.b),
            a: mix(self.a, other.a),
        }
    }

    pub fn to_bytes(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a].map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8)
    }

    /// The color in the linear space used for lighting.
    pub fn to_linear(self) -> Vec3 {
        let channel = |value: f32| {
            let value = value.clamp(0.0, 1.0);
            if value <= 0.040_45 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        Vec3::new(channel(self.r), channel(self.g), channel(self.b))
    }
}

impl Default for Color {
    fn default() -> Self {
        Self::WHITE
    }
}

/// Position, rotation and scale relative to the parent. Every game object has one.
#[derive(Component, Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct Transform {
    pub position: Vec3,
    /// Euler angles in degrees, applied in the order Z, X, Y.
    ///
    /// Stored as angles rather than as a quaternion, so that values typed in the
    /// Inspector stay as they are.
    pub rotation: Vec3,
    pub scale: Vec3,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Vec3::ZERO,
            scale: Vec3::ONE,
        }
    }
}

impl Transform {
    pub fn from_position(position: Vec3) -> Self {
        Self {
            position,
            ..Self::default()
        }
    }

    pub fn quaternion(&self) -> Quat {
        let [x, y, z] = self.rotation.to_array().map(f32::to_radians);
        Quat::from_euler(EulerRot::YXZ, y, x, z)
    }

    pub fn set_quaternion(&mut self, rotation: Quat) {
        let (y, x, z) = rotation.normalize().to_euler(EulerRot::YXZ);
        // Removes noise like 89.99999 that would end up in scene files.
        self.rotation = Vec3::new(x, y, z).map(|angle| round(angle.to_degrees(), 1e4));
    }

    pub fn matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.quaternion(), self.position)
    }

    /// Combines the transforms of an entity and everything above it.
    pub fn world_matrix(world: &World, entity: Entity) -> Mat4 {
        ancestors(world, entity).fold(Mat4::IDENTITY, |matrix, transform| {
            transform.matrix() * matrix
        })
    }

    /// The product of the rotations, which uneven scales do not influence.
    pub fn world_rotation(world: &World, entity: Entity) -> Quat {
        ancestors(world, entity)
            .fold(Quat::IDENTITY, |rotation, transform| {
                transform.quaternion() * rotation
            })
            .normalize()
    }

    /// The closest transform to a matrix. Shear, which rotated children of
    /// unevenly scaled parents can have, is lost.
    pub fn from_matrix(matrix: Mat4) -> Self {
        let (scale, rotation, position) = matrix.to_scale_rotation_translation();
        let mut transform = Self {
            position: position.map(|v| round(v, 1e5)),
            rotation: Vec3::ZERO,
            scale: scale.map(|v| round(v, 1e5)),
        };
        transform.set_quaternion(rotation);
        transform
    }
}

/// The transforms from an entity up to its root.
fn ancestors(world: &World, entity: Entity) -> impl Iterator<Item = &Transform> {
    let parent = |entity: &Entity| world.get::<ChildOf>(*entity).map(ChildOf::parent);
    std::iter::successors(Some(entity), parent).filter_map(|entity| world.get(entity))
}

fn round(value: f32, steps: f32) -> f32 {
    // Adding zero turns -0 into 0.
    (value * steps).round() / steps + 0.0
}

/// Draws a mesh at the position of the object.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct MeshRenderer {
    pub mesh: MeshReference,
    /// One for each part of the mesh. Parts without one get the material of the engine.
    pub materials: Vec<MaterialReference>,
    /// Multiplies the color of the materials. Objects that differ only in this are drawn
    /// together, so it is faster than materials with other colors.
    pub color: Color,
    pub cast_shadows: bool,
    pub receive_shadows: bool,
}

impl Default for MeshRenderer {
    fn default() -> Self {
        Self {
            mesh: MeshReference::default(),
            materials: Vec::new(),
            color: Color::WHITE,
            cast_shadows: true,
            receive_shadows: true,
        }
    }
}

/// Draws a mesh that bones move. The position of the object itself has no effect.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct SkinnedMeshRenderer {
    pub mesh: MeshReference,
    /// As in [`MeshRenderer`].
    pub materials: Vec<MaterialReference>,
    pub color: Color,
    pub cast_shadows: bool,
    pub receive_shadows: bool,
    /// The objects that move the mesh, in the order in which it knows them.
    pub bones: Vec<ObjectReference>,
}

impl Default for SkinnedMeshRenderer {
    fn default() -> Self {
        Self {
            mesh: MeshReference::NONE,
            materials: Vec::new(),
            color: Color::WHITE,
            cast_shadows: true,
            receive_shadows: true,
            bones: Vec::new(),
        }
    }
}

/// What a camera shows where there are no objects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub enum CameraBackground {
    /// The sky, or the color if the scene has none.
    #[default]
    Sky,
    Color,
}

/// Shows the scene in the Game view, looking along its Z axis.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct Camera {
    /// Without perspective, as 2D games need it.
    pub orthographic: bool,
    /// Half of the height of the view in units, if the camera is orthographic.
    #[reflect(@0.001..=100_000.0_f32)]
    pub orthographic_size: f32,
    /// Vertical angle in degrees, if the camera is not orthographic.
    #[reflect(@1.0..=179.0_f32)]
    pub field_of_view: f32,
    #[reflect(@0.001..=1000.0_f32)]
    pub near_plane: f32,
    #[reflect(@0.01..=100_000.0_f32)]
    pub far_plane: f32,
    pub background_type: CameraBackground,
    pub background: Color,
    /// The active camera with the highest priority is used.
    pub priority: i32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            orthographic: false,
            orthographic_size: 5.0,
            field_of_view: 60.0,
            near_plane: 0.3,
            far_plane: 1000.0,
            background_type: CameraBackground::Sky,
            background: Color::new(0.19, 0.3, 0.47),
            priority: 0,
        }
    }
}

impl Camera {
    pub fn projection(&self, aspect_ratio: f32) -> Mat4 {
        let near = self.near_plane.max(0.001);
        let far = self.far_plane.max(near + 0.001);
        let aspect_ratio = aspect_ratio.max(0.001);
        if self.orthographic {
            let height = self.orthographic_size.max(0.001);
            let width = height * aspect_ratio;
            return orthographic(-width, width, -height, height, near, far);
        }
        let angle = self.field_of_view.clamp(1.0, 179.0).to_radians();
        perspective(angle, aspect_ratio, near, far)
    }
}

/// Light from one direction, like the sun: the Z axis of the object.
/// Only the first active one in the hierarchy can have shadows.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct DirectionalLight {
    pub color: Color,
    #[reflect(@0.0..=100.0_f32)]
    pub intensity: f32,
    pub shadows: bool,
    /// How dark shadows are. With 1, no light of this source reaches them.
    #[reflect(@0.0..=1.0_f32)]
    pub shadow_strength: f32,
}

impl Default for DirectionalLight {
    fn default() -> Self {
        Self {
            color: Color::new(1.0, 0.957, 0.839),
            intensity: 1.0,
            shadows: true,
            shadow_strength: 1.0,
        }
    }
}

/// Light in all directions from a point, like a bulb.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct PointLight {
    pub color: Color,
    #[reflect(@0.0..=1000.0_f32)]
    pub intensity: f32,
    /// How far the light reaches, in meters.
    #[reflect(@0.0..=10_000.0_f32)]
    pub range: f32,
}

impl Default for PointLight {
    fn default() -> Self {
        Self {
            color: Color::WHITE,
            intensity: 2.0,
            range: 10.0,
        }
    }
}

/// Light in the shape of a cone along the Z axis of the object, like a torch.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct SpotLight {
    pub color: Color,
    #[reflect(@0.0..=1000.0_f32)]
    pub intensity: f32,
    /// How far the light reaches, in meters.
    #[reflect(@0.0..=10_000.0_f32)]
    pub range: f32,
    /// The whole angle of the cone in degrees.
    #[reflect(@1.0..=179.0_f32)]
    pub spot_angle: f32,
    /// Inside of this angle the light has its full strength.
    #[reflect(@0.0..=179.0_f32)]
    pub inner_spot_angle: f32,
}

impl Default for SpotLight {
    fn default() -> Self {
        Self {
            color: Color::WHITE,
            intensity: 4.0,
            range: 10.0,
            spot_angle: 45.0,
            inner_spot_angle: 25.0,
        }
    }
}

/// What surrounds the scene. It is the background of cameras, lights objects from all
/// sides, and can be seen in shiny materials. The first active one is used.
///
/// The rotation of the object around Y turns the image.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct Sky {
    /// A picture of all directions, twice as wide as it is high, for example an HDR file.
    /// The colors are used without one.
    pub panorama: ImageReference,
    pub top_color: Color,
    pub horizon_color: Color,
    pub ground_color: Color,
    /// How bright the sky is, also in reflections.
    #[reflect(@0.0..=100.0_f32)]
    pub brightness: f32,
    /// How much it lights objects.
    #[reflect(@0.0..=10.0_f32)]
    pub ambient_intensity: f32,
    #[reflect(@0.0..=1.0_f32)]
    pub reflection_intensity: f32,
}

impl Default for Sky {
    fn default() -> Self {
        Self {
            panorama: ImageReference::default(),
            top_color: Color::new(0.33, 0.51, 0.75),
            horizon_color: Color::new(0.76, 0.83, 0.88),
            ground_color: Color::new(0.38, 0.36, 0.34),
            brightness: 1.0,
            ambient_intensity: 1.0,
            reflection_intensity: 1.0,
        }
    }
}

/// How shadows are drawn. Set from the settings of the project.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct ShadowQuality {
    /// How far from the camera there are shadows, in meters. 0 turns them off.
    pub distance: f32,
    /// The width of each of the shadow maps in pixels.
    pub resolution: u32,
}

impl Default for ShadowQuality {
    fn default() -> Self {
        Self {
            distance: 80.0,
            resolution: 2048,
        }
    }
}

/// Time in the running game, for use in systems.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Time {
    /// Seconds since the previous update.
    pub delta: f32,
    /// Seconds since the game started.
    pub elapsed: f64,
    /// How fast time passes; 0 stops it.
    pub scale: f64,
}

impl Default for Time {
    fn default() -> Self {
        Self {
            delta: 0.0,
            elapsed: 0.0,
            scale: 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_order_matches_unity() {
        let transform = Transform {
            rotation: Vec3::new(30.0, 40.0, 50.0),
            ..Default::default()
        };
        let expected = Quat::from_rotation_y(40_f32.to_radians())
            * Quat::from_rotation_x(30_f32.to_radians())
            * Quat::from_rotation_z(50_f32.to_radians());
        assert!(transform.quaternion().angle_between(expected) < 1e-3);
    }

    #[test]
    fn matrix_round_trip() {
        let transform = Transform {
            position: Vec3::new(1.5, -2.0, 3.0),
            rotation: Vec3::new(30.0, 40.0, 50.0),
            scale: Vec3::new(1.0, 2.0, 3.0),
        };
        let result = Transform::from_matrix(transform.matrix());
        assert!(result.position.abs_diff_eq(transform.position, 1e-3));
        assert!(result.rotation.abs_diff_eq(transform.rotation, 1e-2));
        assert!(result.scale.abs_diff_eq(transform.scale, 1e-3));
    }

    #[test]
    fn colors_are_converted_to_linear() {
        assert_eq!(Color::WHITE.to_linear(), Vec3::ONE);
        assert!((Color::new(0.5, 0.0, 0.0).to_linear().x - 0.214).abs() < 1e-3);
    }
}
