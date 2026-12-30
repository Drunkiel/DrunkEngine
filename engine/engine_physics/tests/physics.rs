//! Runs physics on scenes as the editor does.
#![allow(clippy::unwrap_used, reason = "a failed test may panic")]

use std::{collections::BTreeMap, sync::Arc};

use engine_physics::{
    CollisionMessage, MessageKind, Messages, Physics, PhysicsConfig, QueryOptions,
    register_functions,
};
use engine_project::sections::PhysicsSettings;
use engine_scene::{
    ComponentRegistry, ObjectId, ObjectReference, Scene,
    assets::Assets,
    components::Transform,
    engine_assets::{AssetLibrary, ModelSettings},
    glam::{Vec3, vec3},
    interop::InteropValue,
    mesh::PrimitiveMesh,
    models,
    physics::{
        BoxCollider, FixedJoint, HingeJoint, RIGIDBODY, Rigidbody, SphereCollider, SpringJoint,
    },
    templates::ObjectTemplate,
};

const DELTA: f32 = 0.02;

fn scene() -> Scene {
    let mut registry = ComponentRegistry::with_engine_components();
    register_functions(&mut registry);
    Scene::new(Arc::new(registry))
}

fn add(scene: &mut Scene, mesh: PrimitiveMesh, position: Vec3) -> ObjectId {
    let id = ObjectTemplate::Mesh(mesh).create(scene, None);
    scene.edit_component(id, |t: &mut Transform| t.position = position);
    id
}

fn add_body(scene: &mut Scene, mesh: PrimitiveMesh, position: Vec3) -> ObjectId {
    let id = add(scene, mesh, position);
    scene.add_component(id, RIGIDBODY);
    id
}

fn start(scene: &mut Scene) {
    start_with(scene, &PhysicsSettings::default());
}

fn start_with(scene: &mut Scene, settings: &PhysicsSettings) {
    let all = Messages::from_bits(0b11_1111);
    let listeners = BTreeMap::from([("Listener".to_owned(), all)]);
    let config = PhysicsConfig::new(settings);
    Physics::start(scene.world_mut(), config, DELTA, listeners);
}

fn run(scene: &mut Scene, seconds: f32) -> Vec<CollisionMessage> {
    let steps = (seconds / DELTA).round() as usize;
    (0..steps)
        .flat_map(|_| Physics::step(scene.world_mut(), true))
        .collect()
}

fn position(scene: &Scene, id: ObjectId) -> Vec3 {
    scene.world_matrix(id).w_axis.truncate()
}

type Argument<'a> = &'a dyn Fn(&mut Vec<u8>);

fn call(scene: &mut Scene, id: ObjectId, function: &str, arguments: &[Argument<'_>]) -> Vec<u8> {
    let registry = scene.registry().clone();
    let component = registry.index_of(RIGIDBODY).unwrap();
    let functions = registry.at(component).unwrap().functions();
    let index = functions.iter().position(|f| f.name == function).unwrap();
    let mut bytes = Vec::new();
    arguments.iter().for_each(|write| write(&mut bytes));
    let mut result = Vec::new();
    assert!(scene.call_function(id, component, index, &bytes, &mut result));
    result
}

fn velocity(scene: &mut Scene, id: ObjectId) -> Vec3 {
    let bytes = call(scene, id, "get_velocity", &[]);
    Vec3::read(&mut bytes.as_slice()).unwrap()
}

fn active_bodies(scene: &Scene) -> usize {
    scene.world().resource::<Physics>().active_bodies()
}

#[test]
fn models_collide_with_their_triangles_or_as_a_convex_shape() {
    let folder = std::env::temp_dir().join(format!("engine_physics_{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("Bowl.obj");
    // An upside-down pyramid without a lid: four sides that meet at the bottom.
    let text = "v 0 0 0\nv -2 1 -2\nv 2 1 -2\nv 2 1 2\nv -2 1 2\n\
                f 1 3 2\nf 1 4 3\nf 1 5 4\nf 1 2 5\n";
    std::fs::write(&path, text).unwrap();
    let mut library = AssetLibrary::open(folder.clone());
    let settings = ModelSettings {
        generate_colliders: true,
        ..ModelSettings::default()
    };
    library.set_model_settings(&path, settings).unwrap();
    let model = library.model_at(&path).unwrap().id;

    let mut scene = scene();
    scene.world_mut().insert_resource(Assets::new(library));
    let still = models::create(&mut scene, model, None).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    // Physics moves this one, so its collider has no dent.
    let moving = models::create(&mut scene, model, None).unwrap();
    scene.edit_component(moving, |t: &mut Transform| {
        t.position = vec3(10.0, -5.0, 0.0)
    });
    scene.add_component(moving, RIGIDBODY);
    scene.edit_component(moving, |body: &mut Rigidbody| {
        body.use_gravity = false;
        body.mass = 1000.0;
        body.freeze_rotation_x = true;
        body.freeze_rotation_z = true;
    });
    let balls = [0.0, 10.0].map(|x| {
        let ball = add_body(&mut scene, PrimitiveMesh::Sphere, vec3(x, 2.0, 0.0));
        scene.edit_component(ball, |t: &mut Transform| t.scale = Vec3::splat(0.4));
        ball
    });
    start(&mut scene);
    run(&mut scene, 3.0);
    let inside = position(&scene, balls[0]);
    assert!(inside.y > 0.1 && inside.y < 0.6, "{inside}");
    assert_eq!(position(&scene, still), Vec3::ZERO);
    let on_top = position(&scene, balls[1]);
    assert!(on_top.y > -4.0, "{on_top}");
}

#[test]
fn objects_fall_and_come_to_rest() {
    let mut scene = scene();
    add(&mut scene, PrimitiveMesh::Plane, Vec3::ZERO);
    let floating = add(&mut scene, PrimitiveMesh::Cube, vec3(0.0, 8.0, 0.0));
    let shapes: Vec<_> = PrimitiveMesh::ALL[..4]
        .iter()
        .enumerate()
        .map(|(i, mesh)| add_body(&mut scene, *mesh, vec3(i as f32 * 2.0 - 3.0, 3.0, 0.0)))
        .collect();
    start(&mut scene);
    run(&mut scene, 0.4);
    // Half of 9.81 times the square of the time.
    let fallen = 3.0 - position(&scene, shapes[0]).y;
    assert!((fallen - 0.8).abs() < 0.05, "{fallen}");
    run(&mut scene, 4.0);
    for (id, height) in shapes.iter().zip([0.5, 0.5, 1.0, 1.0]) {
        let y = position(&scene, *id).y;
        assert!((y - height).abs() < 0.02, "{y} instead of {height}");
    }
    assert_eq!(position(&scene, floating).y, 8.0);
    assert_eq!(active_bodies(&scene), 0);
}

#[test]
fn removing_the_ground_wakes_objects() {
    let mut scene = scene();
    let ground = add(&mut scene, PrimitiveMesh::Plane, Vec3::ZERO);
    let lift = add(&mut scene, PrimitiveMesh::Cube, vec3(3.0, 0.5, 0.0));
    let cube = add_body(&mut scene, PrimitiveMesh::Cube, vec3(0.0, 0.5, 0.0));
    let on_lift = add_body(&mut scene, PrimitiveMesh::Cube, vec3(3.0, 1.5, 0.0));
    start(&mut scene);
    run(&mut scene, 2.0);
    assert_eq!(active_bodies(&scene), 0);

    scene.edit_component(lift, |t: &mut Transform| t.position.x += 2.0);
    run(&mut scene, 1.0);
    assert!(position(&scene, on_lift).y < 0.6);
    run(&mut scene, 2.0);
    assert_eq!(active_bodies(&scene), 0);

    scene.set_active(ground, false);
    run(&mut scene, 1.0);
    assert!(position(&scene, cube).y < -2.0);
    scene.set_active(cube, false);
    let y = position(&scene, cube).y;
    run(&mut scene, 1.0);
    assert_eq!(position(&scene, cube).y, y);
}

#[test]
fn layers_decide_what_collides() {
    let mut scene = scene();
    let ground = add(&mut scene, PrimitiveMesh::Plane, Vec3::ZERO);
    scene.set_layer(ground, 3);
    let normal = add_body(&mut scene, PrimitiveMesh::Cube, vec3(-2.0, 0.6, 0.0));
    let ghost = add_body(&mut scene, PrimitiveMesh::Cube, vec3(2.0, 0.6, 0.0));
    scene.set_layer(ghost, 31);
    let mut settings = PhysicsSettings::default();
    settings.ignored_layers.set_collide(31, 3, false);
    start_with(&mut scene, &settings);
    run(&mut scene, 1.0);
    assert!(position(&scene, normal).y > 0.4);
    assert!(position(&scene, ghost).y < -2.0);

    // Also while the game runs.
    scene.set_layer(normal, 31);
    run(&mut scene, 1.0);
    assert!(position(&scene, normal).y < -2.0);
}

#[test]
fn scripts_get_messages() {
    let mut scene = scene();
    let ground = add(&mut scene, PrimitiveMesh::Plane, Vec3::ZERO);
    let ball = add_body(&mut scene, PrimitiveMesh::Sphere, vec3(0.0, 2.0, 0.0));
    let zone = add(&mut scene, PrimitiveMesh::Cube, vec3(0.0, 1.2, 0.0));
    scene.edit_component(zone, |c: &mut BoxCollider| {
        c.is_trigger = true;
        c.size.y = 0.2;
    });
    // Nobody listens to the messages of the others.
    let quiet = add_body(&mut scene, PrimitiveMesh::Sphere, vec3(3.0, 2.0, 0.0));
    scene.add_script(ball, "Listener");
    scene.add_script(zone, "Listener");
    start(&mut scene);
    let messages = run(&mut scene, 3.0);
    let of = |receiver: ObjectId, kind| {
        messages
            .iter()
            .filter(|m| m.receiver == receiver.raw() && m.kind == kind)
            .collect::<Vec<_>>()
    };
    assert!(
        messages
            .iter()
            .all(|m| m.receiver != quiet.raw() && m.other != quiet.raw())
    );

    let enter = of(ball, MessageKind::CollisionEnter);
    assert_eq!(enter.len(), 1);
    assert_eq!((enter[0].other, enter[0].other_body), (ground.raw(), 0));
    assert_eq!(enter[0].other_collider, 3);
    assert!(enter[0].normal.abs_diff_eq(Vec3::Y, 0.01), "{enter:?}");
    assert!(enter[0].point.length() < 0.2, "{enter:?}");
    // The ground comes closer from below.
    assert!(enter[0].relative_velocity.y > 5.0, "{enter:?}");
    assert!(enter[0].impulse.y > 4.0, "{enter:?}");
    let stays = of(ball, MessageKind::CollisionStay).len();
    assert!(
        stays > 10 && stays < 100,
        "stops when the ball sleeps: {stays}"
    );

    for receiver in [ball, zone] {
        assert_eq!(of(receiver, MessageKind::TriggerEnter).len(), 1);
        assert_eq!(of(receiver, MessageKind::TriggerExit).len(), 1);
    }
    assert_eq!(
        of(zone, MessageKind::TriggerEnter)[0].other_body,
        ball.raw()
    );

    call(
        &mut scene,
        ball,
        "set_velocity",
        &[&|b| vec3(0.0, 5.0, 0.0).write(b)],
    );
    let messages = run(&mut scene, 0.2);
    assert!(
        messages
            .iter()
            .any(|m| m.kind == MessageKind::CollisionExit)
    );
}

#[test]
fn queries_find_colliders() {
    let mut scene = scene();
    let ground = add(&mut scene, PrimitiveMesh::Plane, Vec3::ZERO);
    let ball = add_body(&mut scene, PrimitiveMesh::Sphere, vec3(0.0, 2.0, 0.0));
    scene.set_layer(ball, 5);
    start(&mut scene);
    // Works before the first step.
    let world = scene.world_mut();
    let cast = |world: &mut _, options| {
        Physics::raycast(
            world,
            vec3(0.0, 9.0, 0.0),
            Vec3::NEG_Y * 3.0,
            100.0,
            options,
        )
    };
    let hit = cast(world, QueryOptions::default()).unwrap();
    assert_eq!(
        (hit.object, hit.body, hit.collider),
        (ball.raw(), ball.raw(), 1)
    );
    assert!((hit.distance - 6.5).abs() < 1e-3);
    assert!(hit.normal.abs_diff_eq(Vec3::Y, 1e-3));
    let without_ball = QueryOptions {
        layers: !(1 << 5),
        ..Default::default()
    };
    let hit = cast(world, without_ball).unwrap();
    assert_eq!((hit.object, hit.body), (ground.raw(), 0));
    assert!((hit.distance - 9.0).abs() < 1e-3);
    let all = Physics::raycast_all(
        world,
        vec3(0.0, 9.0, 0.0),
        Vec3::NEG_Y,
        100.0,
        QueryOptions::default(),
    );
    assert_eq!(all.len(), 2);
    // From inside of the ball.
    let inside = vec3(0.0, 2.0, 0.0);
    let hit = Physics::raycast(world, inside, Vec3::NEG_Y, 100.0, QueryOptions::default());
    assert_eq!(hit.unwrap().object, ground.raw());
    let options = QueryOptions::default();
    let hit = Physics::sphere_cast(world, vec3(0.7, 9.0, 0.0), 0.5, Vec3::NEG_Y, 100.0, options);
    assert_eq!(hit.unwrap().object, ball.raw());
    assert_eq!(
        Physics::overlap_sphere(world, vec3(0.0, 3.0, 0.0), 0.6, options).len(),
        1
    );
    let half = Vec3::splat(3.0);
    assert_eq!(
        Physics::overlap_box(world, Vec3::ZERO, half, Default::default(), options).len(),
        2
    );

    // New objects can be found at once.
    let cube = add(&mut scene, PrimitiveMesh::Cube, Vec3::ZERO);
    let world = scene.world_mut();
    assert_eq!(
        Physics::overlap_sphere(world, vec3(0.0, 0.3, 0.0), 0.1, options).len(),
        1
    );
    scene.remove(cube);
    assert!(
        Physics::overlap_sphere(scene.world_mut(), vec3(0.0, 0.3, 0.0), 0.1, options).is_empty()
    );
}

#[test]
fn colliders_of_children_belong_to_the_body() {
    let mut scene = scene();
    add(&mut scene, PrimitiveMesh::Plane, Vec3::ZERO);
    let folder = scene.create("Folder", None);
    scene.edit_component(folder, |t: &mut Transform| {
        t.position = vec3(1.0, 5.0, 1.0);
        t.rotation.y = 90.0;
        t.scale = Vec3::splat(2.0);
    });
    let body = scene.create("Body", Some(folder));
    scene.add_component(body, RIGIDBODY);
    let leg = ObjectTemplate::Mesh(PrimitiveMesh::Cube).create(&mut scene, Some(body));
    scene.edit_component(leg, |t: &mut Transform| t.position.y = -1.0);
    start(&mut scene);
    run(&mut scene, 3.0);
    // The leg is two meters below the body, and two meters high.
    assert!((position(&scene, body).y - 3.0).abs() < 0.02);
    assert!((position(&scene, leg).y - 1.0).abs() < 0.02);
    assert!((position(&scene, body).x - 1.0).abs() < 0.02);
    assert_eq!(
        scene.component::<Transform>(leg).unwrap().position,
        vec3(0.0, -1.0, 0.0)
    );

    // Shorter now, so that the body falls again.
    scene.edit_component(leg, |t: &mut Transform| t.position.y = -0.5);
    run(&mut scene, 3.0);
    assert!(
        (position(&scene, body).y - 2.0).abs() < 0.02,
        "{}",
        position(&scene, body)
    );

    scene.remove_component(body, RIGIDBODY);
    let before = position(&scene, body);
    run(&mut scene, 1.0);
    assert_eq!(position(&scene, body), before);
}

#[test]
fn forces_move_objects() {
    let mut scene = scene();
    let body = add_body(&mut scene, PrimitiveMesh::Cube, Vec3::ZERO);
    scene.edit_component(body, |body: &mut Rigidbody| {
        body.use_gravity = false;
        body.mass = 2.0;
    });
    start(&mut scene);
    let push = |mode: i32| move |bytes: &mut Vec<u8>| mode.write(bytes);
    let force = |bytes: &mut Vec<u8>| vec3(10.0, 0.0, 0.0).write(bytes);
    // Force, Impulse, VelocityChange, Acceleration.
    for (mode, expected) in [(0, 0.1), (1, 5.1), (2, 15.1), (5, 15.3)] {
        call(&mut scene, body, "add_force", &[&force, &push(mode)]);
        let x = velocity(&mut scene, body).x;
        assert!((x - expected).abs() < 1e-4, "{x} instead of {expected}");
    }
    run(&mut scene, 1.0);
    assert!((position(&scene, body).x - 15.3).abs() < 0.01);

    // Moved by hand, without losing the velocity.
    scene.edit_component(body, |t: &mut Transform| t.position = vec3(0.0, 5.0, 0.0));
    run(&mut scene, DELTA);
    assert!(position(&scene, body).abs_diff_eq(vec3(15.3 * DELTA, 5.0, 0.0), 1e-3));

    // New objects can be used at once.
    let new = add_body(&mut scene, PrimitiveMesh::Cube, vec3(0.0, 20.0, 0.0));
    call(
        &mut scene,
        new,
        "set_velocity",
        &[&|b| vec3(0.0, 0.0, 3.0).write(b)],
    );
    run(&mut scene, 1.0);
    assert!((position(&scene, new).z - 3.0).abs() < 0.01);
}

#[test]
fn kinematic_objects_push_others() {
    let mut scene = scene();
    add(&mut scene, PrimitiveMesh::Plane, Vec3::ZERO);
    let wall = add_body(&mut scene, PrimitiveMesh::Cube, vec3(-2.0, 0.5, 0.0));
    scene.edit_component(wall, |body: &mut Rigidbody| body.is_kinematic = true);
    let ball = add_body(&mut scene, PrimitiveMesh::Sphere, vec3(0.0, 0.5, 0.0));
    start(&mut scene);
    for _ in 0..100 {
        // Scripts change the position that is shown.
        scene.edit_component(wall, |t: &mut Transform| t.position.x += 0.02);
        Physics::step(scene.world_mut(), true);
        Physics::show(scene.world_mut(), 0.5);
    }
    assert!(
        (position(&scene, wall).x).abs() < 1e-3,
        "{}",
        position(&scene, wall)
    );
    assert!(position(&scene, ball).x > 0.95);
}

#[test]
fn movement_is_shown_between_steps() {
    let mut scene = scene();
    let body = add_body(&mut scene, PrimitiveMesh::Cube, Vec3::ZERO);
    scene.edit_component(body, |body: &mut Rigidbody| body.use_gravity = false);
    start(&mut scene);
    call(
        &mut scene,
        body,
        "set_velocity",
        &[&|b| vec3(5.0, 0.0, 0.0).write(b)],
    );
    let x = |scene: &Scene| position(scene, body).x;
    Physics::step(scene.world_mut(), true);
    assert!((x(&scene) - 0.1).abs() < 1e-5);
    Physics::show(scene.world_mut(), 0.25);
    assert!((x(&scene) - 0.025).abs() < 1e-5);
    Physics::hide_interpolation(scene.world_mut());
    assert!((x(&scene) - 0.1).abs() < 1e-5);
    Physics::show(scene.world_mut(), 0.5);
    // What is shown is not taken for a change.
    Physics::step(scene.world_mut(), true);
    assert!((x(&scene) - 0.2).abs() < 1e-5);

    // The end of a movement is shown too.
    call(
        &mut scene,
        body,
        "set_velocity",
        &[&|b| Vec3::ZERO.write(b)],
    );
    for _ in 0..2 {
        Physics::step(scene.world_mut(), false);
        Physics::show(scene.world_mut(), 0.5);
    }
    assert!((x(&scene) - 0.2).abs() < 1e-5);
}

#[test]
fn far_away_objects_below_others_move_evenly() {
    let mut scene = scene();
    let folder = scene.create("Folder", None);
    scene.edit_component(folder, |t: &mut Transform| {
        t.position = vec3(700.0, 20.0, -900.0);
        t.rotation = vec3(20.0, 50.0, 10.0);
        t.scale = Vec3::splat(3.0);
    });
    let body = scene.create("Body", Some(folder));
    scene.add_component(body, RIGIDBODY);
    scene.edit_component(body, |body: &mut Rigidbody| body.use_gravity = false);
    let before = position(&scene, body);
    start(&mut scene);
    call(
        &mut scene,
        body,
        "set_velocity",
        &[&|b| vec3(1.0, 0.0, 0.0).write(b)],
    );
    for frame in 0..200 {
        // One and a half frames for every step.
        if frame % 3 != 0 {
            Physics::hide_interpolation(scene.world_mut());
            Physics::step(scene.world_mut(), true);
        }
        Physics::show(scene.world_mut(), (frame % 3) as f32 / 3.0);
        // Something else about the object changes all the time.
        scene.edit_component(body, |t: &mut Transform| t.scale.x += 0.001);
    }
    Physics::hide_interpolation(scene.world_mut());
    let moved = position(&scene, body) - before;
    assert!(
        moved.abs_diff_eq(vec3(133.0 * DELTA, 0.0, 0.0), 0.05),
        "{moved}"
    );
}

#[test]
fn joints_hold_objects() {
    let mut scene = scene();
    let door = add_body(&mut scene, PrimitiveMesh::Cube, vec3(0.5, 5.0, 0.0));
    let registry = scene.registry().clone();
    assert!(registry.get("engine.hinge_joint").is_some());
    scene.add_component(door, "engine.hinge_joint");
    scene.edit_component(door, |joint: &mut HingeJoint| {
        joint.anchor = vec3(-0.5, 0.0, 0.0);
        joint.axis = Vec3::Y;
        joint.use_motor = true;
        joint.motor_velocity = 90.0;
        joint.use_limits = true;
        joint.max_angle = 45.0;
    });
    let lamp = add_body(&mut scene, PrimitiveMesh::Sphere, vec3(10.0, 0.0, 0.0));
    scene.add_component(lamp, "engine.spring_joint");
    scene.edit_component(lamp, |joint: &mut SpringJoint| {
        joint.connected_anchor = vec3(10.0, 4.0, 0.0);
        joint.distance = 2.0;
        joint.damper = 3.0;
    });
    let first = add_body(&mut scene, PrimitiveMesh::Cube, vec3(20.0, 0.0, 0.0));
    let second = scene.create("Second", None);
    scene.edit_component(second, |t: &mut Transform| {
        t.position = vec3(22.0, 0.0, 0.0)
    });
    // Adds the Rigidbody too.
    scene.add_component(second, "engine.fixed_joint");
    scene.edit_component(second, |joint: &mut FixedJoint| {
        joint.connected_body = ObjectReference::new(Some(first));
    });
    start(&mut scene);
    run(&mut scene, 0.25);
    let angle = scene.component::<Transform>(door).unwrap().rotation.y;
    assert!((angle - 22.5).abs() < 3.0, "{angle}");
    run(&mut scene, 10.0);
    let angle = scene.component::<Transform>(door).unwrap().rotation.y;
    assert!((angle - 45.0).abs() < 1.0, "{angle}");
    let hinge = scene
        .world_matrix(door)
        .transform_point3(vec3(-0.5, 0.0, 0.0));
    assert!(hinge.abs_diff_eq(vec3(0.0, 5.0, 0.0), 0.01), "{hinge}");
    // The weight of one kilogram stretches the spring by 9.81 / 50.
    let y = position(&scene, lamp).y;
    assert!((y - (4.0 - 2.0 - 0.196)).abs() < 0.02, "{y}");
    let offset = position(&scene, second) - position(&scene, first);
    assert!(position(&scene, first).y < -50.0);
    assert!((offset.length() - 2.0).abs() < 0.02, "{offset}");

    // Turning the motor around keeps the angle that the limits are measured from.
    scene.edit_component(door, |joint: &mut HingeJoint| joint.motor_velocity = -90.0);
    run(&mut scene, 2.0);
    let angle = scene.component::<Transform>(door).unwrap().rotation.y;
    assert!(angle.abs() < 1.0, "{angle}");
    // Without the other object there is nothing to hold on to.
    scene.remove(first);
    run(&mut scene, 0.1);
}

#[test]
fn copies_are_connected_to_copies() {
    let mut scene = scene();
    let root = scene.create("Root", None);
    let a = scene.create("A", Some(root));
    scene.add_component(a, RIGIDBODY);
    let b = scene.create("B", Some(root));
    scene.add_component(b, "engine.fixed_joint");
    scene.edit_component(b, |joint: &mut FixedJoint| {
        joint.connected_body = ObjectReference::new(Some(a));
    });
    let copy = scene.duplicate(root).unwrap();
    let copies = scene.siblings(Some(copy));
    let joint = scene.component::<FixedJoint>(copies[1]).unwrap();
    assert_eq!(joint.connected_body.get(), Some(copies[0]));
}

#[test]
fn nested_bodies_move_on_their_own() {
    let mut scene = scene();
    let parent = add_body(&mut scene, PrimitiveMesh::Cube, Vec3::ZERO);
    let child = ObjectTemplate::Mesh(PrimitiveMesh::Sphere).create(&mut scene, Some(parent));
    scene.edit_component(child, |t: &mut Transform| t.position = vec3(0.0, 3.0, 0.0));
    scene.add_component(child, RIGIDBODY);
    scene.edit_component(child, |body: &mut Rigidbody| body.use_gravity = false);
    start(&mut scene);
    run(&mut scene, 2.0);
    assert!(position(&scene, parent).y < -15.0);
    assert!(
        (position(&scene, child).y - 3.0).abs() < 1e-3,
        "{}",
        position(&scene, child)
    );
    assert_eq!(
        scene.component::<SphereCollider>(child).unwrap().radius,
        0.5
    );
}
