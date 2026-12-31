use std::sync::Arc;

use bevy_ecs::entity::Entity;
use engine_scene::{
    Scene, animation::Animator, assets::Assets, engine_assets::animation::ClipAsset,
};

use crate::{
    binding::{Binding, BoundClip},
    pose::{Combine, Pose},
    prepare::{Prepared, for_avatar},
};

/// Shows a clip on the objects of a scene without a running game, for the editor.
///
/// Fields of scripts stay as they are.
pub struct ClipPreview {
    binding: Binding,
    clip: BoundClip,
}

impl ClipPreview {
    /// Remembers the values that the clip changes. The character moves away from its object
    /// if the clip says so.
    pub fn new(scene: &Scene, root: Entity, clip: Arc<ClipAsset>) -> Self {
        let mut binding = Binding::new(root, scene.registry().clone());
        let world = scene.world();
        let assets = world.get_resource::<Assets>();
        let avatar = world
            .get::<Animator>(root)
            .map(|animator| animator.avatar.0);
        let asset = assets.map_or(clip.clone(), |assets| {
            let avatar = avatar.and_then(|avatar| assets.avatar(avatar));
            for_avatar(assets, &clip, avatar.as_ref())
        });
        let clip = binding.bind(world, Prepared { asset, root: None });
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
