//! Tells which objects touch.

use std::{
    collections::BTreeMap,
    ops::{BitOr, BitOrAssign, Range},
    sync::{Mutex, PoisonError},
};

use engine_scene::{ObjectId, bevy_ecs::entity::Entity, glam::Vec3};
use rapier3d::{
    dynamics::{RigidBodySet, SoftBodySet, SoftBodyTearEvent},
    geometry::{ColliderHandle, ColliderSet, CollisionEvent, ContactPair},
    pipeline::EventHandler,
};

use crate::physics::Physics;

/// The kinds of messages that a class of scripts receives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Messages(u32);

impl Messages {
    pub const NONE: Self = Self(0);

    /// One bit for every [`MessageKind`], in their order.
    pub fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    pub fn contains(self, kind: MessageKind) -> bool {
        self.0 & (1 << kind as u32) != 0
    }

    /// Without the messages of 2D physics, which 3D physics does not have to collect.
    pub(crate) fn only_3d(listeners: BTreeMap<String, Self>) -> BTreeMap<String, Self> {
        Self::only(listeners, 0..MessageKind::CollisionEnter2D as u32)
    }

    pub(crate) fn only_2d(listeners: BTreeMap<String, Self>) -> BTreeMap<String, Self> {
        let first = MessageKind::CollisionEnter2D as u32;
        Self::only(listeners, first..MessageKind::TriggerExit2D as u32 + 1)
    }

    fn only(mut listeners: BTreeMap<String, Self>, kinds: Range<u32>) -> BTreeMap<String, Self> {
        let mask = kinds.fold(0, |mask, kind| mask | 1 << kind);
        listeners.retain(|_, messages| {
            messages.0 &= mask;
            *messages != Self::NONE
        });
        listeners
    }
}

impl From<MessageKind> for Messages {
    fn from(kind: MessageKind) -> Self {
        Self(1 << kind as u32)
    }
}

impl BitOr for Messages {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl BitOrAssign for Messages {
    fn bitor_assign(&mut self, other: Self) {
        *self = *self | other;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum MessageKind {
    CollisionEnter,
    CollisionStay,
    CollisionExit,
    TriggerEnter,
    TriggerStay,
    TriggerExit,
    CollisionEnter2D,
    CollisionStay2D,
    CollisionExit2D,
    TriggerEnter2D,
    TriggerStay2D,
    TriggerExit2D,
}

/// Something that the scripts of one object want to know. Can be passed to other
/// languages as it is.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct CollisionMessage {
    pub receiver: u64,
    /// The object with the other collider.
    pub other: u64,
    /// The object with the Rigidbody that the other collider belongs to, or 0.
    pub other_body: u64,
    pub kind: MessageKind,
    /// The position of the component in [`COLLIDERS`](engine_scene::physics::COLLIDERS)
    /// followed by [`COLLIDERS_2D`](engine_scene::physics_2d::COLLIDERS_2D).
    pub other_collider: u32,
    /// Zero for triggers and when a collision ends. So are the vectors below.
    pub point: Vec3,
    /// Points from the other object to the receiver.
    pub normal: Vec3,
    /// How the other object moved relative to the receiver before they touched.
    pub relative_velocity: Vec3,
    /// What pushed the receiver away during the step, in newton seconds.
    pub impulse: Vec3,
}

/// Two colliders in the order of their handles.
pub type Pair = [(u32, u32); 2];

fn pair(a: ColliderHandle, b: ColliderHandle) -> Pair {
    let mut pair = [a.into_raw_parts(), b.into_raw_parts()];
    pair.sort_unstable();
    pair
}

/// Collects events during a step, on several threads.
#[derive(Default)]
pub struct Collector(Mutex<Vec<Event>>);

struct Event {
    pair: Pair,
    colliders: [ColliderHandle; 2],
    has_started: bool,
    is_trigger: bool,
    contact: Contact,
}

/// From the point of view of the first collider.
#[derive(Clone, Copy, Default)]
struct Contact {
    point: Vec3,
    normal: Vec3,
    relative_velocity: Vec3,
    impulse: Vec3,
}

impl EventHandler for Collector {
    fn handle_collision_event(
        &self,
        bodies: &RigidBodySet,
        colliders: &ColliderSet,
        event: CollisionEvent,
        contact_pair: Option<&ContactPair>,
    ) {
        // An object that was removed or turned off does not send messages.
        if event.removed() {
            return;
        }
        // Now, because the step will change the velocities.
        let contact = contact_pair
            .filter(|_| event.started())
            .map(|pair| contact_of(pair, bodies, colliders))
            .unwrap_or_default();
        // The order of the colliders is that of the pair, if there is one.
        let handles = contact_pair.map_or([event.collider1(), event.collider2()], |pair| {
            [pair.collider1, pair.collider2]
        });
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Event {
                pair: pair(handles[0], handles[1]),
                colliders: handles,
                has_started: event.started(),
                is_trigger: event.sensor(),
                contact,
            });
    }

    fn handle_contact_force_event(
        &self,
        _dt: f32,
        _bodies: &RigidBodySet,
        _colliders: &ColliderSet,
        _contact_pair: &ContactPair,
        _total_force_magnitude: f32,
    ) {
    }

    fn handle_soft_body_tear_event(&self, _soft_bodies: &SoftBodySet, _event: &SoftBodyTearEvent) {}
}

fn contact_of(pair: &ContactPair, bodies: &RigidBodySet, colliders: &ColliderSet) -> Contact {
    let (Some((manifold, point)), Some(first)) =
        (pair.find_deepest_contact(), colliders.get(pair.collider1))
    else {
        return Contact::default();
    };
    let point = first.position().transform_point(point.local_p1);
    let velocity = |collider| {
        colliders
            .get(collider)
            .and_then(|collider| bodies.get(collider.parent()?))
            .map_or(Vec3::ZERO, |body| body.velocity_at_point(point))
    };
    Contact {
        point,
        // Rapier's points from the first to the second.
        normal: -manifold.data.normal,
        relative_velocity: velocity(pair.collider2) - velocity(pair.collider1),
        impulse: -pair.total_impulse(),
    }
}

/// One side of a pair.
struct Side {
    /// The object with the collider.
    object: Receiver,
    collider: u32,
    /// The object with the Rigidbody.
    body: Option<Receiver>,
    is_awake: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct Receiver {
    id: ObjectId,
    messages: Messages,
}

impl Physics {
    /// Turns the events of a step into messages, in an order that does not depend on
    /// the threads.
    pub(crate) fn collect_messages(&mut self) {
        let events = self.collector.0.get_mut();
        let mut events = std::mem::take(events.unwrap_or_else(PoisonError::into_inner));
        if events.is_empty() && self.touching.is_empty() {
            return;
        }
        events.sort_by_key(|event| event.pair);

        // Those that touched before this step and still do.
        let mut touching = std::mem::take(&mut self.touching);
        for event in &events {
            touching.remove(&event.pair);
        }
        touching.retain(|pair, is_trigger| {
            let kind = if *is_trigger {
                MessageKind::TriggerStay
            } else {
                MessageKind::CollisionStay
            };
            let handles =
                pair.map(|(index, generation)| ColliderHandle::from_raw_parts(index, generation));
            let contact = (!*is_trigger)
                .then(|| self.world.narrow_phase.contact_pair(handles[0], handles[1]))
                .flatten();
            let (handles, contact) = match contact {
                Some(pair) => (
                    [pair.collider1, pair.collider2],
                    contact_of(pair, &self.world.bodies, &self.world.colliders),
                ),
                None => (handles, Contact::default()),
            };
            self.send(kind, handles, contact)
        });
        self.touching = touching;

        for event in events {
            let kind = match (event.is_trigger, event.has_started) {
                (false, true) => MessageKind::CollisionEnter,
                (false, false) => MessageKind::CollisionExit,
                (true, true) => MessageKind::TriggerEnter,
                (true, false) => MessageKind::TriggerExit,
            };
            let mut contact = event.contact;
            if event.has_started {
                // Known only after the step.
                let [first, second] = event.colliders;
                contact.impulse = self
                    .world
                    .narrow_phase
                    .contact_pair(first, second)
                    .map_or(Vec3::ZERO, |pair| -pair.total_impulse());
            }
            let still_exists = self.send(kind, event.colliders, contact);
            let stay = if event.is_trigger {
                MessageKind::TriggerStay
            } else {
                MessageKind::CollisionStay
            };
            if event.has_started
                && still_exists
                && event.colliders.iter().any(|c| self.receives(*c, stay))
            {
                self.touching.insert(event.pair, event.is_trigger);
            }
        }
    }

    fn receives(&self, collider: ColliderHandle, kind: MessageKind) -> bool {
        self.side(collider).is_some_and(|side| {
            side.object.messages.contains(kind)
                || side.body.is_some_and(|body| body.messages.contains(kind))
        })
    }

    fn side(&self, collider: ColliderHandle) -> Option<Side> {
        let receiver = |user_data| {
            let state = self.objects.get(&entity(user_data))?;
            Some(Receiver {
                id: state.id,
                messages: state.messages,
            })
        };
        let collider = self.world.colliders.get(collider)?;
        let body = collider
            .parent()
            .and_then(|body| self.world.bodies.get(body));
        Some(Side {
            object: receiver(collider.user_data)?,
            collider: (collider.user_data >> 64) as u32,
            body: body.and_then(|body| receiver(body.user_data)),
            is_awake: body.is_some_and(|body| !body.is_sleeping()),
        })
    }

    /// Returns `false` if one of the colliders does not exist any more.
    fn send(
        &mut self,
        kind: MessageKind,
        colliders: [ColliderHandle; 2],
        contact: Contact,
    ) -> bool {
        let (Some(first), Some(second)) = (self.side(colliders[0]), self.side(colliders[1])) else {
            return false;
        };
        let is_stay = matches!(kind, MessageKind::CollisionStay | MessageKind::TriggerStay);
        // As long as nothing moves, nobody has to know.
        if is_stay && !first.is_awake && !second.is_awake {
            return true;
        }
        let opposite = Contact {
            point: contact.point,
            normal: -contact.normal,
            relative_velocity: -contact.relative_velocity,
            impulse: -contact.impulse,
        };
        self.send_to(kind, &first, &second, contact);
        self.send_to(kind, &second, &first, opposite);
        true
    }

    fn send_to(&mut self, kind: MessageKind, side: &Side, other: &Side, contact: Contact) {
        let is_trigger = matches!(
            kind,
            MessageKind::TriggerEnter | MessageKind::TriggerStay | MessageKind::TriggerExit
        );
        // Collisions concern the whole body. Triggers are often used on their own.
        let body = side.body.unwrap_or(side.object);
        let collider = (is_trigger && body != side.object).then_some(side.object);
        for receiver in [Some(body), collider].into_iter().flatten() {
            if receiver.messages.contains(kind) {
                self.messages.push(CollisionMessage {
                    receiver: receiver.id.raw(),
                    other: other.object.id.raw(),
                    other_body: other.body.map_or(0, |body| body.id.raw()),
                    kind,
                    other_collider: other.collider,
                    point: contact.point,
                    normal: contact.normal,
                    relative_velocity: contact.relative_velocity,
                    impulse: contact.impulse,
                });
            }
        }
    }
}

/// The entity of a body or collider.
pub fn entity(user_data: u128) -> Entity {
    Entity::from_bits(user_data as u64)
}
