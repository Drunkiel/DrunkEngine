//! Measures a scene with many moving objects:
//!
//! `cargo run -p engine_physics --example benchmark --release -- 5000`
#![allow(clippy::unwrap_used, reason = "not part of the engine")]

use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

use engine_physics::{Physics, PhysicsConfig, register_functions};
use engine_scene::{
    ComponentRegistry, Scene, SnapshotCache,
    components::Transform,
    glam::{Mat4, Vec2, Vec3, vec3},
    interop::InteropValue,
    mesh::PrimitiveMesh,
    physics::RIGIDBODY,
    render::{self, ViewPoint},
    sprites::ScreenCanvases,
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
    let ground = ObjectTemplate::Mesh(PrimitiveMesh::Plane).create(&mut scene, None);
    scene.edit_component(ground, |t: &mut Transform| t.scale = vec3(20.0, 1.0, 20.0));
    // Columns that fall over and into each other.
    let width = 25;
    let shapes = [
        PrimitiveMesh::Cube,
        PrimitiveMesh::Sphere,
        PrimitiveMesh::Capsule,
    ];
    for i in 0..count {
        let id = ObjectTemplate::Mesh(shapes[i % 3]).create(&mut scene, None);
        let layer = i / (width * width);
        let (x, z) = (i % width, i / width % width);
        scene.edit_component(id, |t: &mut Transform| {
            t.position = vec3(
                x as f32 * 1.3 + layer as f32 * 0.11,
                1.0 + layer as f32 * 2.1,
                z as f32 * 1.3 + layer as f32 * 0.07,
            );
        });
        scene.add_component(id, RIGIDBODY);
    }
    println!(
        "{count} objects, {} threads",
        std::thread::available_parallelism().unwrap()
    );

    let time = Instant::now();
    Physics::start(
        scene.world_mut(),
        PhysicsConfig::default(),
        DELTA,
        BTreeMap::new(),
    );
    println!("start: {:.1?}", time.elapsed());

    let time = Instant::now();
    let mut rows = 0;
    scene.visit_hierarchy(|_, _, _| {
        rows += 1;
        true
    });
    println!("visit {rows} objects: {:.1?}", time.elapsed());
    let mut cache = SnapshotCache::default();
    for name in ["first snapshot", "next snapshot"] {
        let time = Instant::now();
        let snapshot = scene.snapshot_changes(&mut cache);
        println!("{name}: {:.1?}", time.elapsed());
        std::hint::black_box(snapshot);
    }

    for period in 0..12 {
        let mut times = [const { Vec::new() }; 4];
        for _ in 0..50 {
            let mut measure = |index: usize, run: &mut dyn FnMut()| {
                let time = Instant::now();
                run();
                times[index].push(time.elapsed());
            };
            measure(0, &mut || {
                Physics::step(scene.world_mut(), false);
            });
            measure(1, &mut || Physics::show(scene.world_mut(), 0.5));
            measure(2, &mut || {
                std::hint::black_box(render::collect(
                    &scene,
                    ViewPoint {
                        view: Mat4::IDENTITY,
                        projection: Mat4::IDENTITY,
                        size: Vec2::ONE,
                    },
                    ScreenCanvases::Overlay(Vec2::ONE),
                ));
            });
            // Nothing has changed, so this is the cost of finding that out.
            measure(3, &mut || Physics::sync_transforms(scene.world_mut()));
        }
        let [step, show, collect, sync] = times.map(|times| {
            let sum: Duration = times.iter().sum();
            (sum / times.len() as u32, times.into_iter().max().unwrap())
        });
        println!(
            "second {period:2}: {:4} awake, step {:6.2?} (longest {:6.2?}), show {:6.2?}, collect {:6.2?}, sync {:6.2?}",
            scene.world().resource::<Physics>().active_bodies(),
            step.0,
            step.1,
            show.0,
            collect.0,
            sync.0,
        );
    }

    let registry = scene.registry().clone();
    let component = registry.index_of(RIGIDBODY).unwrap();
    let functions = registry.at(component).unwrap().functions();
    let add_force = functions
        .iter()
        .position(|f| f.name == "add_force")
        .unwrap();
    let mut arguments = Vec::new();
    Vec3::Y.write(&mut arguments);
    0_i32.write(&mut arguments);
    let bodies = scene.siblings(None);
    let time = Instant::now();
    for id in &bodies[1..] {
        scene.call_function(*id, component, add_force, &arguments, &mut Vec::new());
    }
    println!("AddForce for each object: {:.2?}", time.elapsed());

    let time = Instant::now();
    for _ in 0..100 {
        let id = ObjectTemplate::Mesh(PrimitiveMesh::Sphere).create(&mut scene, None);
        scene.add_component(id, RIGIDBODY);
        Physics::sync_transforms(scene.world_mut());
        scene.remove(id);
        Physics::sync_transforms(scene.world_mut());
    }
    println!("create and remove an object: {:.2?}", time.elapsed() / 100);
}
