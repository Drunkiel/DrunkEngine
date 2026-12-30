//! The data of physics components. `engine_physics` simulates them.
//!
//! Sizes and offsets are in the space of the object, so its scale applies to them.

use bevy_ecs::{component::Component, entity::Entity, world::World};
use bevy_reflect::{Reflect, std_traits::ReflectDefault};
use glam::Vec3;

use crate::{ObjectReference, RequiredComponent, assets::MeshReference};

pub const RIGIDBODY: &str = "engine.rigidbody";

/// Lets physics move the object. Colliders on it and below it are its shape.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct Rigidbody {
    /// In kilograms.
    #[reflect(@0.0001..=1_000_000.0_f32)]
    pub mass: f32,
    /// How fast the object loses speed by itself.
    #[reflect(@0.0..=1000.0_f32)]
    pub drag: f32,
    #[reflect(@0.0..=1000.0_f32)]
    pub angular_drag: f32,
    pub use_gravity: bool,
    /// Moves only when a script moves it, and pushes other objects away.
    pub is_kinematic: bool,
    pub interpolation: RigidbodyInterpolation,
    pub collision_detection: CollisionDetectionMode,
    pub freeze_position_x: bool,
    pub freeze_position_y: bool,
    pub freeze_position_z: bool,
    pub freeze_rotation_x: bool,
    pub freeze_rotation_y: bool,
    pub freeze_rotation_z: bool,
}

impl Default for Rigidbody {
    fn default() -> Self {
        Self {
            mass: 1.0,
            drag: 0.0,
            angular_drag: 0.05,
            use_gravity: true,
            is_kinematic: false,
            interpolation: RigidbodyInterpolation::Interpolate,
            collision_detection: CollisionDetectionMode::Discrete,
            freeze_position_x: false,
            freeze_position_y: false,
            freeze_position_z: false,
            freeze_rotation_x: false,
            freeze_rotation_y: false,
            freeze_rotation_z: false,
        }
    }
}

/// What is shown between two steps of physics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub enum RigidbodyInterpolation {
    /// The last step. Movement can look uneven.
    None,
    /// A position between the last two steps.
    #[default]
    Interpolate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub enum CollisionDetectionMode {
    /// Very fast objects can pass through thin ones.
    #[default]
    Discrete,
    /// Also finds collisions between two steps, which takes more time.
    Continuous,
}

/// Fields that every collider has.
macro_rules! colliders {
    ($(
        $(#[$attribute:meta])*
        $name:ident {
            $($(#[$field_attribute:meta])* $field:ident: $type:ty = $default:expr,)*
        }
    )*) => {$(
        $(#[$attribute])*
        #[derive(Component, Clone, Debug, PartialEq, Reflect)]
        #[reflect(Default)]
        pub struct $name {
            /// Reports what is inside instead of stopping it.
            pub is_trigger: bool,
            #[reflect(@0.0..=10.0_f32)]
            pub friction: f32,
            /// 0 does not bounce, 1 loses no speed.
            #[reflect(@0.0..=1.0_f32)]
            pub bounciness: f32,
            $($(#[$field_attribute])* pub $field: $type,)*
        }

        impl Default for $name {
            fn default() -> Self {
                Self {
                    is_trigger: false,
                    friction: 0.6,
                    bounciness: 0.0,
                    $($field: $default,)*
                }
            }
        }
    )*};
}

colliders! {
    BoxCollider {
        center: Vec3 = Vec3::ZERO,
        size: Vec3 = Vec3::ONE,
    }
    SphereCollider {
        center: Vec3 = Vec3::ZERO,
        #[reflect(@0.0..=100_000.0_f32)]
        radius: f32 = 0.5,
    }
    CapsuleCollider {
        center: Vec3 = Vec3::ZERO,
        #[reflect(@0.0..=100_000.0_f32)]
        radius: f32 = 0.5,
        /// Including the round ends.
        #[reflect(@0.0..=100_000.0_f32)]
        height: f32 = 2.0,
        direction: CapsuleDirection = CapsuleDirection::Y,
    }
    /// Has the shape of a mesh. In an object with a Rigidbody that is not kinematic,
    /// meshes of models are always convex.
    MeshCollider {
        mesh: MeshReference = MeshReference::default(),
        /// Uses the smallest shape without dents around the mesh. This is faster.
        convex: bool = false,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub enum CapsuleDirection {
    X,
    #[default]
    Y,
    Z,
}

impl CapsuleDirection {
    pub fn axis(self) -> Vec3 {
        match self {
            Self::X => Vec3::X,
            Self::Y => Vec3::Y,
            Self::Z => Vec3::Z,
        }
    }
}

/// The ids of the collider components. An object can have one of each.
pub const COLLIDERS: [&str; 4] = [
    "engine.box_collider",
    "engine.sphere_collider",
    "engine.capsule_collider",
    "engine.mesh_collider",
];

/// A collider with the scale of its object applied. Positions are relative to the
/// object and follow its rotation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Collider {
    pub shape: ColliderShape,
    pub center: Vec3,
    pub is_trigger: bool,
    pub friction: f32,
    pub bounciness: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColliderShape {
    Box {
        half_size: Vec3,
    },
    Sphere {
        radius: f32,
    },
    /// Two half spheres at the distance `half_length` from the center.
    Capsule {
        axis: Vec3,
        half_length: f32,
        radius: f32,
    },
    Mesh {
        mesh: MeshReference,
        convex: bool,
        scale: Vec3,
    },
}

impl Collider {
    /// The collider component with this position in [`COLLIDERS`], if the entity has
    /// it. `scale` is that of the object in the world.
    pub fn read(world: &World, entity: Entity, component: usize, scale: Vec3) -> Option<Self> {
        let size = scale.abs();
        macro_rules! collider {
            ($component:ident, $center:expr, $shape:expr) => {
                Some(Self {
                    shape: $shape,
                    center: $center,
                    is_trigger: $component.is_trigger,
                    friction: $component.friction.max(0.0),
                    bounciness: $component.bounciness.max(0.0),
                })
            };
        }
        match component {
            0 => {
                let component = world.get::<BoxCollider>(entity)?;
                let half_size = component.size.abs() * size * 0.5;
                collider!(
                    component,
                    component.center * scale,
                    ColliderShape::Box { half_size }
                )
            }
            1 => {
                let component = world.get::<SphereCollider>(entity)?;
                // Stays round with uneven scales.
                let radius = component.radius * size.max_element();
                collider!(
                    component,
                    component.center * scale,
                    ColliderShape::Sphere { radius }
                )
            }
            2 => {
                let component = world.get::<CapsuleCollider>(entity)?;
                let axis = component.direction.axis();
                let radius = component.radius * (size * (Vec3::ONE - axis)).max_element();
                let half_length = component.height * 0.5 * size.dot(axis) - radius;
                collider!(
                    component,
                    component.center * scale,
                    ColliderShape::Capsule {
                        axis,
                        half_length: half_length.max(0.0),
                        radius,
                    }
                )
            }
            3 => {
                let component = world.get::<MeshCollider>(entity)?;
                let (mesh, convex) = (component.mesh, component.convex);
                collider!(
                    component,
                    Vec3::ZERO,
                    ColliderShape::Mesh {
                        mesh,
                        convex,
                        scale
                    }
                )
            }
            _ => None,
        }
    }
}

/// Holds two objects together as they are when the game starts.
#[derive(Component, Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(Default)]
pub struct FixedJoint {
    /// Without one, the object is attached to the world.
    #[reflect(@RequiredComponent(RIGIDBODY))]
    pub connected_body: ObjectReference,
    /// Whether the two objects can collide with each other.
    pub enable_collision: bool,
}

/// Lets an object rotate around an axis, like a door.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct HingeJoint {
    /// Without one, the object is attached to the world.
    #[reflect(@RequiredComponent(RIGIDBODY))]
    pub connected_body: ObjectReference,
    /// Whether the two objects can collide with each other.
    pub enable_collision: bool,
    /// A point on the axis.
    pub anchor: Vec3,
    pub axis: Vec3,
    pub use_limits: bool,
    /// In degrees, from the rotation at the start.
    #[reflect(@-180.0..=180.0_f32)]
    pub min_angle: f32,
    #[reflect(@-180.0..=180.0_f32)]
    pub max_angle: f32,
    pub use_motor: bool,
    /// In degrees per second.
    pub motor_velocity: f32,
    /// The torque that the motor has to reach its velocity.
    #[reflect(@0.0..=1_000_000.0_f32)]
    pub motor_force: f32,
}

impl Default for HingeJoint {
    fn default() -> Self {
        Self {
            connected_body: ObjectReference::default(),
            enable_collision: false,
            anchor: Vec3::ZERO,
            axis: Vec3::Y,
            use_limits: false,
            min_angle: 0.0,
            max_angle: 90.0,
            use_motor: false,
            motor_velocity: 90.0,
            motor_force: 100.0,
        }
    }
}

/// Pulls or pushes two points of objects until they are at a distance.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct SpringJoint {
    /// Without one, the object is attached to a point of the world.
    #[reflect(@RequiredComponent(RIGIDBODY))]
    pub connected_body: ObjectReference,
    /// Whether the two objects can collide with each other.
    pub enable_collision: bool,
    pub anchor: Vec3,
    /// The point of the other object, or a position in the world.
    pub connected_anchor: Vec3,
    #[reflect(@0.0..=100_000.0_f32)]
    pub distance: f32,
    /// The force in newtons for every meter away from the distance.
    #[reflect(@0.0..=1_000_000.0_f32)]
    pub spring: f32,
    /// Slows the movement down, so that it comes to an end.
    #[reflect(@0.0..=1_000_000.0_f32)]
    pub damper: f32,
}

impl Default for SpringJoint {
    fn default() -> Self {
        Self {
            connected_body: ObjectReference::default(),
            enable_collision: false,
            anchor: Vec3::ZERO,
            connected_anchor: Vec3::ZERO,
            distance: 1.0,
            spring: 50.0,
            damper: 1.0,
        }
    }
}
