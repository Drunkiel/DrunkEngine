use std::sync::Arc;

use bevy_ecs::entity::Entity;
use engine_scene::{Scene, engine_assets::animation::ClipAsset};

use crate::{
    binding::{Binding, BoundClip},
    pose::{Combine, Pose},
};

/// Shows a clip on the objects of a scene without a running game, for the editor.
///
/// Fields of scripts stay as they are.
pub struct ClipPreview {
    binding: Binding,
    clip: BoundClip,
}

impl ClipPreview {
    /// Remembers the values that the clip changes.
    pub fn new(scene: &Scene, root: Entity, clip: Arc<ClipAsset>) -> Self {
        let mut binding = Binding::new(root, scene.registry().clone());
        let clip = binding.bind(scene.world(), clip);
        Self { binding, clip }
    }

    /// Shows the clip at a time in seconds.
    pub fn show(&mut self, scene: &mut Scene, time: f32) {
        let mut pose = Pose::default();
        pose.clear(&self.binding.defaults);
        self.clip.sample(time, 1.0, false, &mut pose);
        let mut values = self.binding.defaults.clone();
        pose.apply(Combine::Base(&self.binding.defaults), None, &mut values);
        self.binding
            .write(scene.world_mut(), &values, &mut Vec::new());
    }

    /// Gives the objects the values that they had before.
    pub fn restore(mut self, scene: &mut Scene) {
        self.binding.restore(scene.world_mut());
    }
}
