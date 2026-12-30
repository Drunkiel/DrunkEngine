use bevy_ecs::{entity::Entity, resource::Resource, world::World};

/// Entities whose place in the scene, activity, layer, scripts or set of
/// components has changed. Everything below them may be affected too.
///
/// Only recorded while the world contains this resource, for systems that keep
/// their own copy of the scene. Each of them has its own list, see
/// [`start`](Self::start). Values of components are not recorded, because
/// `bevy_ecs` already does that.
#[derive(Resource, Default)]
pub struct StructureChanges(Vec<Option<Vec<Entity>>>);

/// The list of one system in [`StructureChanges`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeReader(usize);

impl StructureChanges {
    /// Records changes for one more system, until it calls [`stop`](Self::stop).
    pub fn start(world: &mut World) -> ChangeReader {
        let mut changes = world.get_resource_or_init::<Self>();
        let free = changes.0.iter().position(Option::is_none);
        let index = free.unwrap_or_else(|| {
            changes.0.push(None);
            changes.0.len() - 1
        });
        changes.0[index] = Some(Vec::new());
        ChangeReader(index)
    }

    pub fn stop(world: &mut World, reader: ChangeReader) {
        if let Some(mut changes) = world.get_resource_mut::<Self>() {
            if let Some(list) = changes.0.get_mut(reader.0) {
                *list = None;
            }
            if changes.0.iter().all(Option::is_none) {
                world.remove_resource::<Self>();
            }
        }
    }

    /// Whether there is nothing to [`take`](Self::take).
    pub fn is_empty(&self, reader: ChangeReader) -> bool {
        !matches!(self.0.get(reader.0), Some(Some(list)) if !list.is_empty())
    }

    /// What has changed since the last call, in the order of the changes. Entities may
    /// be listed twice, and may not exist any more.
    pub fn take(&mut self, reader: ChangeReader) -> Vec<Entity> {
        self.0
            .get_mut(reader.0)
            .and_then(Option::as_mut)
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// Notes that something about an object has changed that systems keep track of, such as
    /// whether it is active. The scene does this for all changes made through it.
    pub fn add(world: &mut World, entity: Entity) {
        if let Some(mut changes) = world.get_resource_mut::<Self>() {
            for list in changes.0.iter_mut().flatten() {
                // Several changes in a row usually affect the same object.
                if list.last() != Some(&entity) {
                    list.push(entity);
                }
            }
        }
    }
}
