//! Measures how long many Animators take in a frame.
//!
//! Run it with `cargo run --release -p engine_animation --example benchmark`. It uses the
//! project `test_projects/animation/animations`.

use std::{path::Path, sync::Arc, time::Instant};

use engine_animation::{Animators, ScriptDefaults, register_functions};
use engine_scene::{
    ComponentRegistry, Scene, SceneFile,
    animation::{ANIMATOR, Animator},
    assets::Assets,
    components::Transform,
    engine_assets::AssetLibrary,
};

const FRAMES: u32 = 200;
const DELTA: f32 = 1.0 / 60.0;

fn main() {
    let project = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test_projects/animation/animations/Assets");
    for (title, scene, object) in [
        ("characters with 16 bones and 2 layers", "Main", "Figure"),
        ("sprites", "Sprites", "Hero"),
    ] {
        println!("{title}:");
        for count in [100, 1000] {
            measure(&project, scene, object, count);
        }
    }
}

fn measure(project: &Path, name: &str, object: &str, count: u32) {
    let mut registry = ComponentRegistry::with_engine_components();
    register_functions(&mut registry);
    let mut scene = Scene::new(Arc::new(registry));
    let library = AssetLibrary::open(project.to_owned());
    scene.world_mut().insert_resource(Assets::new(library));
    let file = std::fs::read(project.join(format!("Scenes/{name}.scene"))).expect("the scene");
    let file: SceneFile = serde_json::from_slice(&file).expect("a scene");
    scene.load(&file);
    let first = scene.descendants(None).into_iter().find(|id| {
        let found = scene.object(*id);
        found.is_some_and(|found| found.name == object) && scene.has_component(*id, ANIMATOR)
    });
    let first = first.expect("the object with an Animator");
    let copy = scene.copy(first).expect("a copy");
    for id in scene.descendants(None) {
        if id != first {
            scene.edit_component(id, |animator: &mut Animator| animator.enabled = false);
        }
    }
    for index in 1..count {
        let id = scene.paste(&copy, None).expect("another object");
        scene.edit_component(id, |transform: &mut Transform| {
            transform.position.x = index as f32;
        });
    }

    Animators::start(&mut scene, ScriptDefaults::default());
    let world = scene.world_mut();
    // The first frame makes the instances.
    let start = Instant::now();
    Animators::update(world, DELTA, DELTA);
    let first_frame = start.elapsed();
    let start = Instant::now();
    for _ in 0..FRAMES {
        std::hint::black_box(Animators::update(world, DELTA, DELTA));
    }
    println!(
        "  {count:5}: {:7.3} ms per frame, {:7.3} ms for the first one",
        start.elapsed().as_secs_f64() * 1000.0 / f64::from(FRAMES),
        first_frame.as_secs_f64() * 1000.0,
    );
}
