//! Tells which objects touch.

use std::sync::{Mutex, PoisonError};

use engine_scene::{ObjectId, bevy_ecs::entity::Entity, glam::Vec2};
use rapier2d::{
    dynamics::{RigidBodySet, SoftBodySet, SoftBodyTearEvent},
    geometry::{ColliderHandle, ColliderSet, CollisionEvent, ContactPair},
    pipeline::EventHandler,
};

use super::Physics2D;
use crate::{CollisionMessage, MessageKind, Messages};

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
    point: Vec2,
    normal: Vec2,
    relative_velocity: Vec2,
    impulse: Vec2,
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
            .map_or(Vec2::ZERO, |body| body.velocity_at_point(point))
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

impl Physics2D {
    /// Turns the events of a step into messages, in an order that does not depend on
    /// the threads.
    pub fn collect_messages(&mut self) {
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
            self.send(stay(*is_trigger), handles, contact)
        });
        self.touching = touching;

        for event in events {
            let kind = match (event.is_trigger, event.has_started) {
                (false, true) => MessageKind::CollisionEnter2D,
                (false, false) => MessageKind::CollisionExit2D,
                (true, true) => MessageKind::TriggerEnter2D,
                (true, false) => MessageKind::TriggerExit2D,
            };
            let mut contact = event.contact;
            if event.has_started {
                // Known only after the step.
                let [first, second] = event.colliders;
                contact.impulse = self
                    .world
                    .narrow_phase
                    .contact_pair(first, second)
                    .map_or(Vec2::ZERO, |pair| -pair.total_impulse());
            }
            let still_exists = self.send(kind, event.colliders, contact);
            let stay = stay(event.is_trigger);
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
            is_awake: body.is_some_and(|body| !body.is_fixed() && !body.is_sleeping()),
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
        let is_stay = matches!(
            kind,
            MessageKind::CollisionStay2D | MessageKind::TriggerStay2D
        );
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
            MessageKind::TriggerEnter2D | MessageKind::TriggerStay2D | MessageKind::TriggerExit2D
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
                    point: contact.point.extend(0.0),
                    normal: contact.normal.extend(0.0),
                    relative_velocity: contact.relative_velocity.extend(0.0),
                    impulse: contact.impulse.extend(0.0),
                });
            }
        }
    }
}

fn stay(is_trigger: bool) -> MessageKind {
    if is_trigger {
        MessageKind::TriggerStay2D
    } else {
        MessageKind::CollisionStay2D
    }
}

/// The entity of a body or collider.
pub fn entity(user_data: u128) -> Entity {
    Entity::from_bits(user_data as u64)
}
