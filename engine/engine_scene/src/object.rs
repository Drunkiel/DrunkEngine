use bevy_ecs::component::Component;
use serde::{Deserialize, Serialize};

/// Identifies a game object within its scene. Unlike an `Entity` it stays the
/// same when the scene is saved, loaded or restored by undo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ObjectId(pub(crate) u64);

impl ObjectId {
    /// For ids that were stored outside of the scene.
    pub fn from_raw(id: u64) -> Self {
        Self(id)
    }

    pub fn raw(self) -> u64 {
        self.0
    }
}

/// Marks an entity as a game object. Only [`Scene`](crate::Scene) creates it.
#[derive(Component, Clone, Debug)]
pub struct GameObject {
    pub(crate) id: ObjectId,
    pub name: String,
    /// Inactive objects and everything below them are not drawn.
    pub active: bool,
}

impl GameObject {
    pub fn id(&self) -> ObjectId {
        self.id
    }
}
