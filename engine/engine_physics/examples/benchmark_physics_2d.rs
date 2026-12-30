//! Measures a scene with many moving 2D objects:
//!
//! `cargo run -p engine_physics --example benchmark_physics_2d --release -- 5000`
#![allow(clippy::unwrap_used, reason = "not part of the engine")]

use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

use engine_physics::{Physics2D, Physics2DConfig, register_functions};
use engine_scene::{
    ComponentRegistry, Scene,
    components::Transform,
    engine_assets::BuiltinSprite,
    glam::vec3,
    physics_2d::{COLLIDERS_2D, RIGIDBODY_2D},
    templates::ObjectTemplate,
};

const DELTA: f32 = 0.02;

fn main() {
    let count = std::env::args()
        .nth(1)
        .map_or(5000, |count| count.parse().unwrap());
    let mut registry = ComponentRegistry::with_engine_components();
    register_functions(&mut registry);
    let mut scene = Scene::new(Arc::new(registry));
    // A box without a lid.
    for (position, scale) in [
        (vec3(0.0, -0.5, 0.0), vec3(122.0, 1.0, 1.0)),
        (vec3(-60.5, 100.0, 0.0), vec3(1.0, 200.0, 1.0)),
        (vec3(60.5, 100.0, 0.0), vec3(1.0, 200.0, 1.0)),
    ] {
        let wall = ObjectTemplate::StaticSprite.create(&mut scene, None);
        scene.edit_component(wall, |t: &mut Transform| {
            (t.position, t.scale) = (position, scale);
        });
    }
    let shapes = [
        BuiltinSprite::Square,
        BuiltinSprite::Circle,
        BuiltinSprite::Capsule,
    ];
    for i in 0..count {
        let id = ObjectTemplate::Sprite(shapes[i % 3]).create(&mut scene, None);
        let row = i / 80;
        scene.edit_component(id, |t: &mut Transform| {
            let shift = (row % 7) as f32 * 0.11;
            t.position = vec3(
                (i % 80) as f32 * 1.4 - 56.0 + shift,
                1.0 + row as f32 * 1.3,
                0.0,
            );
        });
        scene.add_component(id, COLLIDERS_2D[i % 3]);
        scene.add_component(id, RIGIDBODY_2D);
    }
    println!(
        "{count} objects, {} threads",
        std::thread::available_parallelism().unwrap()
    );
    let time = Instant::now();
    Physics2D::start(
        scene.world_mut(),
        Physics2DConfig::default(),
        DELTA,
        BTreeMap::new(),
    );
    println!("start: {:.1?}", time.elapsed());

    for period in 0..12 {
        let mut times = [const { Vec::new() }; 3];
        for _ in 0..50 {
            let mut measure = |index: usize, run: &mut dyn FnMut()| {
                let time = Instant::now();
                run();
                times[index].push(time.elapsed());
            };
            measure(0, &mut || {
                Physics2D::step(scene.world_mut(), false);
            });
            measure(1, &mut || Physics2D::show(scene.world_mut(), 0.5));
            // Nothing has changed, so this is the cost of finding that out.
            measure(2, &mut || Physics2D::sync_transforms(scene.world_mut()));
        }
        let [step, show, sync] = times.map(|times| {
            let sum: Duration = times.iter().sum();
            (sum / times.len() as u32, times.into_iter().max().unwrap())
        });
        println!(
            "second {period:2}: {:4} awake, step {:6.2?} (longest {:6.2?}), show {:6.2?}, sync {:6.2?}",
            scene.world().resource::<Physics2D>().active_bodies(),
            step.0,
            step.1,
            show.0,
            sync.0,
        );
    }
}
