//! Measures how long it takes to prepare many sprites and elements for a picture.
//!
//! Run it with `cargo run --release --example benchmark_2d`.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use engine_scene::{
    ComponentRegistry, Scene,
    components::{Camera, Transform},
    engine_assets::BuiltinSprite,
    glam::{Vec2, vec3},
    render,
    sprites::SpriteRenderer,
    templates::{ObjectTemplate, UiTemplate},
    ui::{
        RectTransform, Text,
        events::{self, UiInput, UiState},
    },
};

const FRAMES: u32 = 100;
const SCREEN: Vec2 = Vec2::new(1920.0, 1080.0);

fn main() {
    println!("sprites:");
    for count in [1000, 5000, 20_000] {
        let mut scene = scene();
        for index in 0..count {
            let sprite = BuiltinSprite::ALL_SHAPES[index % 5];
            let id = ObjectTemplate::Sprite(sprite).create(&mut scene, None);
            let (x, y) = ((index % 200) as f32, (index / 200) as f32);
            scene.edit_component(id, |transform: &mut Transform| {
                transform.position = vec3(x * 0.08 - 8.0, y * 0.09 - 4.5, 0.0);
            });
            scene.edit_component(id, |renderer: &mut SpriteRenderer| {
                renderer.order_in_layer = (index % 7) as i32;
            });
        }
        measure(count, &scene);
    }
    println!("buttons with text:");
    for count in [100, 1000] {
        let mut scene = scene();
        for index in 0..count {
            let button = ObjectTemplate::Ui(UiTemplate::Button).create(&mut scene, None);
            scene.edit_component(button, |rect: &mut RectTransform| {
                rect.anchored_position.y = index as f32;
            });
            let text = scene.descendants(Some(button))[1];
            scene.edit_component(text, |text: &mut Text| {
                text.text = format!("Button {index}")
            });
        }
        measure(count, &scene);
        measure_events(&mut scene);
    }
}

fn scene() -> Scene {
    let mut scene = Scene::new(Arc::new(ComponentRegistry::with_engine_components()));
    let camera = ObjectTemplate::Camera.create(&mut scene, None);
    scene.edit_component(camera, |camera: &mut Camera| camera.orthographic = true);
    scene.edit_component(camera, |transform: &mut Transform| {
        transform.position.z = -10.0;
    });
    scene
}

fn measure(count: usize, scene: &Scene) {
    let mut best = Duration::MAX;
    let mut batches = 0;
    for _ in 0..FRAMES {
        let start = Instant::now();
        let view = render::game_view(scene, SCREEN);
        best = best.min(start.elapsed());
        batches = view.map_or(0, |view| view.contents.sprites.batches.len());
    }
    println!("  {count:>6}: {best:>9.2?} in {batches} batches");
}

/// The reactions of the buttons to the pointer, once per frame of a running game.
fn measure_events(scene: &mut Scene) {
    UiState::start(scene.world_mut());
    let mut best = Duration::MAX;
    for frame in 0..FRAMES {
        let input = UiInput {
            pointer: Some(SCREEN / 2.0 + Vec2::new(0.0, frame as f32)),
            time: f64::from(frame) * 0.016,
            delta: 0.016,
            ..Default::default()
        };
        let start = Instant::now();
        events::update(scene, &input, None, SCREEN);
        best = best.min(start.elapsed());
    }
    println!("          {best:>9.2?} for events");
}
