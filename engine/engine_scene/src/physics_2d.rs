//! The data of 2D physics components. `engine_physics` simulates them.
//!
//! 2D physics works on the X and Y axes of the world and leaves the Z axis alone. Sizes
//! and offsets are in the space of the object, so its scale applies to them.

use bevy_ecs::{component::Component, entity::Entity, world::World};
use bevy_reflect::{Reflect, std_traits::ReflectDefault};
use glam::{Mat4, Quat, Vec2, vec2};

use crate::{ObjectId, Scene, assets::Assets, sprites::SpriteRenderer};

pub const RIGIDBODY_2D: &str = "engine.rigidbody_2d";

/// Lets 2D physics move the object. 2D colliders on it and below it are its shape.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct Rigidbody2D {
    pub body_type: RigidbodyType2D,
    /// In kilograms.
    #[reflect(@0.0001..=1_000_000.0_f32)]
    pub mass: f32,
    /// How fast the object loses speed by itself.
    #[reflect(@0.0..=1000.0_f32)]
    pub drag: f32,
    #[reflect(@0.0..=1000.0_f32)]
    pub angular_drag: f32,
    /// How much of the gravity in the project settings acts on the object.
    pub gravity_scale: f32,
    pub interpolation: RigidbodyInterpolation2D,
    pub collision_detection: CollisionDetectionMode2D,
    pub freeze_position_x: bool,
    pub freeze_position_y: bool,
    pub freeze_rotation: bool,
}

impl Default for Rigidbody2D {
    fn default() -> Self {
        Self {
            body_type: RigidbodyType2D::Dynamic,
            mass: 1.0,
            drag: 0.0,
            angular_drag: 0.05,
            gravity_scale: 1.0,
            interpolation: RigidbodyInterpolation2D::Interpolate,
            collision_detection: CollisionDetectionMode2D::Discrete,
            freeze_position_x: false,
            freeze_position_y: false,
            freeze_rotation: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub enum RigidbodyType2D {
    /// Moved by forces and collisions.
    #[default]
    Dynamic,
    /// Moves only with its velocity or when a script moves it, and pushes others away.
    Kinematic,
    /// Does not move.
    Static,
}

/// What is shown between two steps of physics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub enum RigidbodyInterpolation2D {
    /// The last step. Movement can look uneven.
    None,
    /// A position between the last two steps.
    #[default]
    Interpolate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub enum CollisionDetectionMode2D {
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
            /// The center of the shape.
            pub offset: Vec2,
            $($(#[$field_attribute])* pub $field: $type,)*
        }

        impl Default for $name {
            fn default() -> Self {
                Self {
                    is_trigger: false,
                    friction: 0.4,
                    bounciness: 0.0,
                    offset: Vec2::ZERO,
                    $($field: $default,)*
                }
            }
        }
    )*};
}

colliders! {
    BoxCollider2D {
        size: Vec2 = Vec2::ONE,
    }
    CircleCollider2D {
        #[reflect(@0.0..=100_000.0_f32)]
        radius: f32 = 0.5,
    }
    CapsuleCollider2D {
        /// Including the round ends.
        size: Vec2 = vec2(1.0, 2.0),
        /// Where the round ends are.
        direction: CapsuleDirection2D = CapsuleDirection2D::Vertical,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub enum CapsuleDirection2D {
    #[default]
    Vertical,
    Horizontal,
}

/// The ids of the 2D collider components. An object can have one of each.
pub const COLLIDERS_2D: [&str; 3] = [
    "engine.box_collider_2d",
    "engine.circle_collider_2d",
    "engine.capsule_collider_2d",
];

/// A collider with the scale of its object applied. Positions are relative to the
/// object and follow its rotation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Collider2D {
    pub shape: ColliderShape2D,
    pub offset: Vec2,
    pub is_trigger: bool,
    pub friction: f32,
    pub bounciness: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColliderShape2D {
    Box {
        half_size: Vec2,
    },
    Circle {
        radius: f32,
    },
    /// Two half circles, one at `end` and one at `-end`.
    Capsule {
        end: Vec2,
        radius: f32,
    },
}

impl Collider2D {
    /// The collider component with this position in [`COLLIDERS_2D`], if the entity has
    /// it. `scale` is that of its [`Placement2D`].
    pub fn read(world: &World, entity: Entity, component: usize, scale: Vec2) -> Option<Self> {
        let size = scale.abs();
        macro_rules! collider {
            ($component:ident, $shape:expr) => {
                Some(Self {
                    shape: $shape,
                    offset: $component.offset * scale,
                    is_trigger: $component.is_trigger,
                    friction: $component.friction.max(0.0),
                    bounciness: $component.bounciness.max(0.0),
                })
            };
        }
        match component {
            0 => {
                let component = world.get::<BoxCollider2D>(entity)?;
                let half_size = component.size.abs() * size * 0.5;
                collider!(component, ColliderShape2D::Box { half_size })
            }
            1 => {
                let component = world.get::<CircleCollider2D>(entity)?;
                // Stays round with uneven scales.
                let radius = component.radius * size.max_element();
                collider!(component, ColliderShape2D::Circle { radius })
            }
            2 => {
                let component = world.get::<CapsuleCollider2D>(entity)?;
                let half = component.size.abs() * size * 0.5;
                let (radius, end) = match component.direction {
                    CapsuleDirection2D::Vertical => (half.x, vec2(0.0, half.y - half.x)),
                    CapsuleDirection2D::Horizontal => (half.y, vec2(half.x - half.y, 0.0)),
                };
                let end = end.max(Vec2::ZERO);
                collider!(component, ColliderShape2D::Capsule { end, radius })
            }
            _ => None,
        }
    }
}

/// Where an object is for 2D physics: seen along the Z axis.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Placement2D {
    pub position: Vec2,
    /// In radians, counterclockwise.
    pub angle: f32,
    /// Negative for objects that are mirrored, also by turning them around the Y axis.
    pub scale: Vec2,
}

impl Placement2D {
    pub fn new(world_matrix: Mat4) -> Self {
        let axis = |index: usize| world_matrix.col(index).truncate().truncate();
        let (right, up) = (axis(0), axis(1));
        let height = up.length();
        let (angle, scale) = if height > 1e-6 {
            // The Y axis decides, because objects are usually mirrored to the left and right.
            let direction = up / height;
            let width = right.dot(vec2(direction.y, -direction.x));
            ((-direction.x).atan2(direction.y), vec2(width, height))
        } else {
            (right.y.atan2(right.x), vec2(right.length(), 0.0))
        };
        Self {
            position: axis(3),
            angle,
            scale,
        }
    }

    pub fn rotation(&self) -> Quat {
        Quat::from_rotation_z(self.angle)
    }
}

/// Gives a new collider the size of the sprite of its object.
pub(crate) fn fit_to_sprite(scene: &mut Scene, id: ObjectId, component: &str) {
    let Some(kind) = COLLIDERS_2D.iter().position(|id| *id == component) else {
        return;
    };
    let bounds = scene
        .component::<SpriteRenderer>(id)
        .zip(scene.world().get_resource::<Assets>())
        .and_then(|(renderer, assets)| Some(renderer.bounds(&renderer.sprite.get(assets)?)));
    let Some([min, max]) = bounds else {
        return;
    };
    let (center, extent) = ((min + max) * 0.5, max - min);
    match kind {
        0 => scene.edit_component(id, |collider: &mut BoxCollider2D| {
            collider.offset = center;
            collider.size = extent;
        }),
        1 => scene.edit_component(id, |collider: &mut CircleCollider2D| {
            collider.offset = center;
            collider.radius = extent.max_element() * 0.5;
        }),
        _ => scene.edit_component(id, |collider: &mut CapsuleCollider2D| {
            collider.offset = center;
            collider.size = extent;
            collider.direction = if extent.x > extent.y {
                CapsuleDirection2D::Horizontal
            } else {
                CapsuleDirection2D::Vertical
            };
        }),
    };
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use engine_assets::BuiltinSprite;
    use glam::{Vec3, vec3};

    use super::*;
    use crate::{ComponentRegistry, components::Transform, templates::ObjectTemplate};

    #[test]
    fn mirrored_objects_keep_their_angle() {
        let matrix = |rotation, scale| {
            let transform = Transform {
                position: vec3(1.0, 2.0, 3.0),
                rotation,
                scale,
            };
            Placement2D::new(transform.matrix())
        };
        for (rotation, scale) in [
            (vec3(0.0, 0.0, 30.0), vec3(-2.0, 3.0, 1.0)),
            // Turned around, the angle goes the other way.
            (vec3(0.0, 180.0, -30.0), vec3(2.0, 3.0, 1.0)),
        ] {
            let placement = matrix(rotation, scale);
            assert_eq!(placement.position, vec2(1.0, 2.0));
            assert!((placement.angle.to_degrees() - 30.0).abs() < 1e-3);
            assert!(placement.scale.abs_diff_eq(vec2(-2.0, 3.0), 1e-4));
        }
        let flat = matrix(Vec3::ZERO, vec3(2.0, 0.0, 1.0));
        assert_eq!((flat.angle, flat.scale), (0.0, vec2(2.0, 0.0)));
    }

    #[test]
    fn new_colliders_have_the_size_of_the_sprite() {
        let mut scene = Scene::new(Arc::new(ComponentRegistry::with_engine_components()));
        let capsule = ObjectTemplate::Sprite(BuiltinSprite::Capsule).create(&mut scene, None);
        for id in COLLIDERS_2D {
            scene.add_component(capsule, id);
        }
        let size = vec2(0.5, 1.0);
        let read = |kind, scale| {
            let entity = scene.entity(capsule).unwrap();
            Collider2D::read(scene.world(), entity, kind, scale).unwrap()
        };
        let half_size = size * 0.5;
        let shape = ColliderShape2D::Box { half_size };
        assert_eq!(read(0, Vec2::ONE).shape, shape);
        let shape = ColliderShape2D::Circle { radius: 1.5 };
        assert_eq!(read(1, vec2(-3.0, 1.0)).shape, shape);
        let shape = ColliderShape2D::Capsule {
            end: vec2(0.0, 0.25),
            radius: 0.25,
        };
        assert_eq!(read(2, Vec2::ONE).shape, shape);

        let empty = scene.create("Empty", None);
        scene.add_component(empty, COLLIDERS_2D[0]);
        assert_eq!(
            scene.component::<BoxCollider2D>(empty).unwrap().size,
            Vec2::ONE
        );
    }
}
