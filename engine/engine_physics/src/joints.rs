//! Joints between bodies.

use engine_scene::{
    ObjectId, ObjectReference,
    bevy_ecs::{entity::Entity, world::World},
    glam::Vec3,
    physics::{FixedJoint, HingeJoint, SpringJoint},
};
use rapier3d::{
    dynamics::{
        GenericJoint, GenericJointBuilder, ImpulseJointHandle, JointAxesMask, JointAxis,
        MotorModel, RigidBodyHandle, SpringJointBuilder,
    },
    math::Pose,
};

use crate::physics::{ObjectState, Physics};

/// How fast a motor reaches its velocity, as long as its force allows it.
const MOTOR_DAMPING: f32 = 1e4;

/// The components of an object that connect it to others.
#[derive(Clone, Debug, PartialEq)]
enum Definition {
    Fixed(FixedJoint),
    Hinge(HingeJoint),
    Spring(SpringJoint),
}

pub struct Joint {
    definition: Definition,
    connection: Option<Connection>,
    has_changed: bool,
}

struct Connection {
    handle: ImpulseJointHandle,
    other: RigidBodyHandle,
    /// Where the joint is on the other body and on that of the object.
    frames: [Pose; 2],
}

impl Definition {
    fn all(world: &World, entity: Entity) -> Vec<Self> {
        let fixed = world.get::<FixedJoint>(entity).cloned().map(Self::Fixed);
        let hinge = world.get::<HingeJoint>(entity).cloned().map(Self::Hinge);
        let spring = world.get::<SpringJoint>(entity).cloned().map(Self::Spring);
        [fixed, hinge, spring].into_iter().flatten().collect()
    }

    fn connected_body(&self) -> Option<ObjectId> {
        let reference: ObjectReference = match self {
            Self::Fixed(joint) => joint.connected_body,
            Self::Hinge(joint) => joint.connected_body,
            Self::Spring(joint) => joint.connected_body,
        };
        reference.get()
    }

    /// Whether the joint is at the same place, so that its angle can be kept.
    fn has_same_place(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Fixed(_), Self::Fixed(_)) => true,
            (Self::Hinge(a), Self::Hinge(b)) => a.anchor == b.anchor && a.axis == b.axis,
            (Self::Spring(a), Self::Spring(b)) => {
                a.anchor == b.anchor && a.connected_anchor == b.connected_anchor
            }
            _ => false,
        }
    }

    /// `offset` is the object as seen from the other body.
    fn frames(&self, offset: Pose, scale: Vec3) -> [Pose; 2] {
        match self {
            Self::Fixed(_) => [offset, Pose::identity()],
            Self::Hinge(joint) => {
                let axis = joint.axis.normalize_or(Vec3::Y);
                let rotation = GenericJoint::complete_ang_frame(axis);
                let frame = Pose::from_parts(joint.anchor * scale, rotation);
                [offset * frame, frame]
            }
            Self::Spring(joint) => [
                Pose::from_translation(joint.connected_anchor),
                Pose::from_translation(joint.anchor * scale),
            ],
        }
    }

    fn build(&self, frames: [Pose; 2]) -> GenericJoint {
        let mut result = match self {
            Self::Fixed(_) => GenericJointBuilder::new(JointAxesMask::LOCKED_FIXED_AXES).build(),
            Self::Hinge(joint) => hinge(joint),
            Self::Spring(joint) => SpringJointBuilder::new(
                joint.distance.max(0.0),
                joint.spring.max(0.0),
                joint.damper.max(0.0),
            )
            .build()
            .into(),
        };
        let enable_collision = match self {
            Self::Fixed(joint) => joint.enable_collision,
            Self::Hinge(joint) => joint.enable_collision,
            Self::Spring(joint) => joint.enable_collision,
        };
        result.set_contacts_enabled(enable_collision);
        result.set_local_frame1(frames[0]);
        result.set_local_frame2(frames[1]);
        result
    }
}

fn hinge(joint: &HingeJoint) -> GenericJoint {
    let mut result = GenericJointBuilder::new(JointAxesMask::LOCKED_REVOLUTE_AXES).build();
    if joint.use_limits {
        let min = joint.min_angle.min(joint.max_angle);
        let max = joint.min_angle.max(joint.max_angle);
        result.set_limits(JointAxis::AngX, [min.to_radians(), max.to_radians()]);
    }
    if joint.use_motor {
        result.set_motor_model(JointAxis::AngX, MotorModel::ForceBased);
        let velocity = joint.motor_velocity.to_radians();
        result.set_motor_velocity(JointAxis::AngX, velocity, MOTOR_DAMPING);
        result.set_motor_max_force(JointAxis::AngX, joint.motor_force.max(0.0));
    }
    result
}

impl Physics {
    /// Notices which joints an object has. They are connected when all bodies exist.
    pub(crate) fn read_joints(&mut self, world: &World, entity: Entity, state: &mut ObjectState) {
        let definitions = if state.body.is_some() {
            Definition::all(world, entity)
        } else {
            Vec::new()
        };
        if definitions.is_empty() && state.joints.is_empty() {
            return;
        }
        let was_jointed = !state.joints.is_empty();
        let mut old = std::mem::take(&mut state.joints);
        for definition in definitions {
            let same_kind = |joint: &Joint| {
                std::mem::discriminant(&joint.definition) == std::mem::discriminant(&definition)
            };
            let existing = old
                .iter()
                .position(same_kind)
                .map(|index| old.remove(index));
            let joint = match existing {
                Some(joint) if joint.definition == definition => joint,
                Some(mut joint) => {
                    self.links_changed = true;
                    joint.has_changed = true;
                    if joint.definition.has_same_place(&definition) {
                        joint.definition = definition;
                        joint
                    } else {
                        self.disconnect(joint);
                        Joint::new(definition)
                    }
                }
                None => {
                    self.links_changed = true;
                    Joint::new(definition)
                }
            };
            state.joints.push(joint);
        }
        old.into_iter().for_each(|joint| self.disconnect(joint));
        match (was_jointed, !state.joints.is_empty()) {
            (false, true) => self.jointed.push(entity),
            (true, false) => self.jointed.retain(|jointed| *jointed != entity),
            _ => {}
        }
    }

    fn disconnect(&mut self, joint: Joint) {
        if let Some(connection) = joint.connection {
            // Has no effect if one of the bodies was removed.
            self.world.remove_impulse_joint(connection.handle);
        }
    }

    /// Connects joints that are not connected, or not to the right body.
    pub(crate) fn connect_joints(&mut self) {
        for index in 0..self.jointed.len() {
            let entity = self.jointed[index];
            let Some(mut state) = self.objects.remove(&entity) else {
                continue;
            };
            for joint in &mut state.joints {
                self.connect(joint, state.body, state.scale);
            }
            self.objects.insert(entity, state);
        }
    }

    fn connect(&mut self, joint: &mut Joint, body: Option<RigidBodyHandle>, scale: Vec3) {
        let other = match joint.definition.connected_body() {
            None => Some(self.fixed_body),
            Some(id) => self
                .entities
                .get(&id)
                .and_then(|entity| self.objects.get(entity))
                .and_then(|state| state.body),
        };
        if let Some(connection) = &joint.connection {
            let exists = self
                .world
                .impulse_joints
                .get(connection.handle)
                .is_some_and(|joint| Some(joint.body2()) == body);
            if exists && Some(connection.other) == other {
                if joint.has_changed
                    && let Some(data) = self.world.impulse_joints.get_mut(connection.handle, true)
                {
                    data.data = joint.definition.build(connection.frames);
                }
                joint.has_changed = false;
                return;
            }
            self.world.remove_impulse_joint(connection.handle);
            joint.connection = None;
        }
        let (Some(body), Some(other)) = (body, other) else {
            return;
        };
        let pose = |handle| self.world.bodies.get(handle).map(|body| *body.position());
        if let (Some(own_pose), Some(other_pose)) = (pose(body), pose(other))
            && body != other
        {
            let frames = joint
                .definition
                .frames(other_pose.inv_mul(&own_pose), scale);
            let data = joint.definition.build(frames);
            joint.has_changed = false;
            joint.connection = Some(Connection {
                handle: self.world.insert_impulse_joint(other, body, data),
                other,
                frames,
            });
        }
    }
}

impl Joint {
    fn new(definition: Definition) -> Self {
        Self {
            definition,
            connection: None,
            has_changed: false,
        }
    }
}
