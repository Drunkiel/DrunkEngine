//! Functions of the Audio Source that scripts can call.

use bevy_ecs::{entity::Entity, world::World};
use engine_scene::{
    ComponentRegistry,
    audio::{AUDIO_SOURCE, AudioClipReference, AudioSource},
};

use crate::Audio;

fn read<R: Default>(world: &World, read: impl FnOnce(&Audio) -> R) -> R {
    world.get_resource::<Audio>().map(read).unwrap_or_default()
}

fn change(world: &mut World, change: impl FnOnce(&mut Audio)) {
    if let Some(mut audio) = world.get_resource_mut::<Audio>() {
        change(&mut audio);
    }
}

/// Lets scripts play sounds.
pub fn register_functions(registry: &mut ComponentRegistry) {
    let Some(source) = registry.extend::<AudioSource>(AUDIO_SOURCE) else {
        return;
    };
    source
        .world_function("play", [], |world: &mut World, entity: Entity| {
            Audio::play(world, entity);
        })
        .world_function("stop", [], |world: &mut World, entity: Entity| {
            change(world, |audio| audio.stop_source(entity));
        })
        .world_function("pause", [], |world: &mut World, entity: Entity| {
            change(world, |audio| audio.set_source_paused(entity, true));
        })
        .world_function("un_pause", [], |world: &mut World, entity: Entity| {
            change(world, |audio| audio.set_source_paused(entity, false));
        })
        .world_function(
            "play_one_shot",
            ["clip", "volume_scale"],
            |world: &mut World, entity: Entity, clip: AudioClipReference, volume: f32| {
                Audio::play_one_shot(world, entity, clip, volume);
            },
        )
        .world_function("get_is_playing", [], |world: &mut World, entity: Entity| {
            read(world, |audio| audio.is_playing(entity))
        })
        .world_function("get_time", [], |world: &mut World, entity: Entity| {
            read(world, |audio| audio.time(entity))
        })
        .world_function(
            "set_time",
            ["time"],
            |world: &mut World, entity: Entity, time: f32| {
                change(world, |audio| audio.set_time(entity, time));
            },
        );
}
