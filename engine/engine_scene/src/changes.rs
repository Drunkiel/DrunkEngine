use bevy_ecs::{entity::Entity, resource::Resource, world::World};

/// Entities whose place in the scene, activity, layer, scripts or set of
/// components has changed. Everything below them may be affected too.
///
/// Only recorded while the world contains this resource, for systems that keep
/// their own copy of the scene. Values of components are not recorded, because
/// `bevy_ecs` already does that.
#[derive(Resource, Default)]
pub struct StructureChanges(Vec<Entity>);

impl StructureChanges {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// In the order of the changes. Entities may be listed twice, and may not exist
    /// any more.
    pub fn take(&mut self) -> Vec<Entity> {
        std::mem::take(&mut self.0)
    }

    pub(crate) fn add(world: &mut World, entity: Entity) {
        if let Some(mut changes) = world.get_resource_mut::<Self>() {
            // Several changes in a row usually affect the same object.
            if changes.0.last() != Some(&entity) {
                changes.0.push(entity);
            }
        }
    }
}
