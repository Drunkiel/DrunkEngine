//! Runs 2D physics on scenes as the editor does.
#![allow(clippy::unwrap_used, reason = "a failed test may panic")]

use std::{collections::BTreeMap, sync::Arc};

use engine_physics::{
    CollisionMessage, MessageKind, Messages, Physics, Physics2D, Physics2DConfig, PhysicsConfig,
    QueryOptions2D, QueryShape2D, register_functions,
};
use engine_project::sections::Physics2DSettings;
use engine_scene::{
    ComponentRegistry, ObjectId, Scene, StructureChanges,
    components::Transform,
    engine_assets::BuiltinSprite,
    glam::{Vec2, Vec3, vec2, vec3},
    interop::InteropValue,
    mesh::PrimitiveMesh,
    physics::RIGIDBODY,
    physics_2d::{
        BoxCollider2D, COLLIDERS_2D, CircleCollider2D, RIGIDBODY_2D, Rigidbody2D, RigidbodyType2D,
    },
    templates::ObjectTemplate,
};

const DELTA: f32 = 0.02;
const BOX: &str = COLLIDERS_2D[0];
const CIRCLE: &str = COLLIDERS_2D[1];
const CAPSULE: &str = COLLIDERS_2D[2];

fn scene() -> Scene {
    let mut registry = ComponentRegistry::with_engine_components();
    register_functions(&mut registry);
    Scene::new(Arc::new(registry))
}

/// A sprite with this collider.
fn add(scene: &mut Scene, collider: &str, position: Vec2) -> ObjectId {
    let sprite = match collider {
        CIRCLE => BuiltinSprite::Circle,
        CAPSULE => BuiltinSprite::Capsule,
        _ => BuiltinSprite::Square,
    };
    let id = ObjectTemplate::Sprite(sprite).create(scene, None);
    scene.add_component(id, collider);
    scene.edit_component(id, |t: &mut Transform| t.position = position.extend(0.0));
    id
}

fn add_body(scene: &mut Scene, collider: &str, position: Vec2) -> ObjectId {
    let id = add(scene, collider, position);
    scene.add_component(id, RIGIDBODY_2D);
    id
}

/// 100 meters wide, with its surface at a height of 0.
fn add_ground(scene: &mut Scene) -> ObjectId {
    let id = add(scene, BOX, vec2(0.0, -0.5));
    scene.edit_component(id, |t: &mut Transform| t.scale.x = 100.0);
    id
}

fn start(scene: &mut Scene) {
    start_with(scene, &Physics2DSettings::default());
}

fn start_with(scene: &mut Scene, settings: &Physics2DSettings) {
    let all = Messages::from_bits(0b1111_1111_1111);
    let listeners = BTreeMap::from([("Listener".to_owned(), all)]);
    let config = Physics2DConfig::new(settings);
    Physics2D::start(scene.world_mut(), config, DELTA, listeners);
}

fn run(scene: &mut Scene, seconds: f32) -> Vec<CollisionMessage> {
    let steps = (seconds / DELTA).round() as usize;
    (0..steps)
        .flat_map(|_| Physics2D::step(scene.world_mut(), true))
        .collect()
}

fn position(scene: &Scene, id: ObjectId) -> Vec2 {
    scene.world_matrix(id).w_axis.truncate().truncate()
}

fn angle(scene: &Scene, id: ObjectId) -> f32 {
    scene.component::<Transform>(id).unwrap().rotation.z
}

type Argument<'a> = &'a dyn Fn(&mut Vec<u8>);

fn call(scene: &mut Scene, id: ObjectId, function: &str, arguments: &[Argument<'_>]) -> Vec<u8> {
    let registry = scene.registry().clone();
    let component = registry.index_of(RIGIDBODY_2D).unwrap();
    let functions = registry.at(component).unwrap().functions();
    let index = functions.iter().position(|f| f.name == function).unwrap();
    let mut bytes = Vec::new();
    arguments.iter().for_each(|write| write(&mut bytes));
    let mut result = Vec::new();
    assert!(scene.call_function(id, component, index, &bytes, &mut result));
    result
}

fn velocity(scene: &mut Scene, id: ObjectId) -> Vec2 {
    let bytes = call(scene, id, "get_velocity", &[]);
    Vec2::read(&mut bytes.as_slice()).unwrap()
}

fn active_bodies(scene: &Scene) -> usize {
    scene.world().resource::<Physics2D>().active_bodies()
}

#[test]
fn objects_fall_and_come_to_rest() {
    let mut scene = scene();
    add_ground(&mut scene);
    let bodies: Vec<_> = COLLIDERS_2D
        .iter()
        .enumerate()
        .map(|(i, collider)| add_body(&mut scene, collider, vec2(i as f32 * 2.0, 3.0)))
        .collect();
    scene.edit_component(bodies[0], |t: &mut Transform| t.position.z = 7.0);
    start(&mut scene);
    run(&mut scene, 0.4);
    // Half of 9.81 times the square of the time.
    let fallen = 3.0 - position(&scene, bodies[0]).y;
    assert!((fallen - 0.8).abs() < 0.05, "{fallen}");
    run(&mut scene, 4.0);
    for id in &bodies {
        let y = position(&scene, *id).y;
        assert!((y - 0.5).abs() < 0.02, "{y}");
    }
    // The Z axis belongs to the user.
    let transform = scene.component::<Transform>(bodies[0]).unwrap();
    assert_eq!(
        (transform.position.z, transform.rotation),
        (7.0, Vec3::ZERO)
    );
    assert_eq!(active_bodies(&scene), 0);
}

#[test]
fn both_simulations_run_side_by_side() {
    let mut scene = scene();
    add_ground(&mut scene);
    start(&mut scene);
    Physics::start(
        scene.world_mut(),
        PhysicsConfig::default(),
        DELTA,
        BTreeMap::new(),
    );
    // Both find out about new objects.
    let flat = add_body(&mut scene, BOX, vec2(0.0, 2.0));
    let cube = ObjectTemplate::Mesh(PrimitiveMesh::Cube).create(&mut scene, None);
    scene.edit_component(cube, |t: &mut Transform| t.position = vec3(0.0, 2.0, 0.0));
    scene.add_component(cube, RIGIDBODY);
    for _ in 0..100 {
        Physics2D::step(scene.world_mut(), true);
        Physics::step(scene.world_mut(), true);
    }
    assert!((position(&scene, flat).y - 0.5).abs() < 0.02);
    // The 2D ground does not hold it.
    assert!(position(&scene, cube).y < -10.0);
    Physics::stop(scene.world_mut());
    scene.remove(flat);
    Physics2D::step(scene.world_mut(), true);
    assert_eq!(active_bodies(&scene), 0);
    Physics2D::stop(scene.world_mut());
    assert!(scene.world().get_resource::<StructureChanges>().is_none());
}

#[test]
fn layers_decide_what_collides() {
    let mut scene = scene();
    let ground = add_ground(&mut scene);
    scene.set_layer(ground, 3);
    let through = add_body(&mut scene, BOX, vec2(0.0, 1.0));
    scene.set_layer(through, 31);
    let lands = add_body(&mut scene, BOX, vec2(3.0, 1.0));
    let mut settings = Physics2DSettings::default();
    settings.ignored_layers.set_collide(31, 3, false);
    start_with(&mut scene, &settings);
    run(&mut scene, 2.0);
    assert!(position(&scene, through).y < -5.0);
    assert!((position(&scene, lands).y - 0.5).abs() < 0.02);

    let config = Physics2DConfig::default();
    let mut physics = scene.world_mut().resource_mut::<Physics2D>();
    physics.configure(config, DELTA);
    scene.edit_component(through, |t: &mut Transform| t.position.y = 2.0);
    run(&mut scene, 3.0);
    assert!((position(&scene, through).y - 0.5).abs() < 0.02);
}

#[test]
fn scripts_get_messages() {
    let mut scene = scene();
    let ground = add_ground(&mut scene);
    let ball = add_body(&mut scene, CIRCLE, vec2(0.0, 3.0));
    let zone = scene.create("Zone", None);
    scene.add_component(zone, BOX);
    scene.edit_component(zone, |collider: &mut BoxCollider2D| {
        collider.is_trigger = true;
        collider.offset = vec2(0.0, 1.5);
    });
    scene.add_script(ball, "Listener");
    let silent = add_body(&mut scene, BOX, vec2(5.0, 1.0));
    start(&mut scene);
    let messages = run(&mut scene, 1.5);
    assert!(messages.iter().all(|m| m.receiver == ball.raw()));
    let of = |kind| messages.iter().filter(move |m| m.kind == kind);
    let count = |kind| of(kind).count();
    assert_eq!(count(MessageKind::TriggerEnter2D), 1);
    assert_eq!(count(MessageKind::TriggerExit2D), 1);
    assert!(count(MessageKind::TriggerStay2D) > 3);
    assert_eq!(count(MessageKind::CollisionEnter2D), 1);
    assert!(count(MessageKind::CollisionStay2D) > 5);

    let hit = of(MessageKind::CollisionEnter2D).next().unwrap();
    assert_eq!((hit.other, hit.other_body), (ground.raw(), 0));
    // The box is the first one after the four 3D colliders.
    assert_eq!(hit.other_collider, 4);
    assert!(hit.normal.abs_diff_eq(Vec3::Y, 1e-3), "{}", hit.normal);
    assert!(hit.point.y.abs() < 0.05 && hit.point.z == 0.0);
    assert!(hit.relative_velocity.y > 5.0 && hit.impulse.y > 5.0);

    // Messages end with the object.
    scene.remove(ground);
    assert!(run(&mut scene, 0.1).is_empty());
    assert!(scene.contains(silent));
}

#[test]
fn queries_find_colliders() {
    let mut scene = scene();
    let left = add(&mut scene, BOX, vec2(2.0, 0.0));
    let right = add(&mut scene, CIRCLE, vec2(5.0, 0.0));
    scene.set_layer(right, 4);
    scene.edit_component(left, |collider: &mut BoxCollider2D| {
        collider.is_trigger = true;
    });
    start(&mut scene);
    let all = QueryOptions2D::default();
    let solid = QueryOptions2D {
        include_triggers: false,
        ..all
    };
    let outside = QueryOptions2D {
        include_start: false,
        ..all
    };
    let circle = QueryShape2D::Circle { radius: 0.5 };
    let square = QueryShape2D::Box {
        size: Vec2::ONE,
        angle: 45_f32.to_radians(),
    };
    let world = scene.world_mut();
    for (shape, distance, second) in [
        (QueryShape2D::Point, 1.5, 4.5),
        (circle, 1.0, 4.0),
        (square, 1.5 - 0.5_f32.sqrt(), 4.5 - 0.5_f32.sqrt()),
    ] {
        let cast = |world: &mut _, options, max| {
            Physics2D::cast(world, shape, Vec2::ZERO, vec2(3.0, 0.0), max, options)
        };
        let hit = cast(world, all, f32::INFINITY).unwrap();
        assert_eq!(hit.object, left.raw());
        assert!((hit.distance - distance).abs() < 1e-3, "{shape:?} {hit:?}");
        assert!(hit.point.abs_diff_eq(vec3(1.5, 0.0, 0.0), 1e-3), "{hit:?}");
        assert!(hit.normal.abs_diff_eq(Vec3::NEG_X, 1e-3), "{hit:?}");
        let hit = cast(world, solid, 10.0).unwrap();
        assert_eq!((hit.object, hit.collider), (right.raw(), 5));
        assert!((hit.distance - second).abs() < 1e-3, "{shape:?} {hit:?}");
        assert!(cast(world, all, 0.2).is_none());

        let hits = Physics2D::cast_all(world, shape, Vec2::ZERO, Vec2::X, f32::INFINITY, all);
        let distances: Vec<_> = hits.iter().map(|hit| hit.distance).collect();
        assert_eq!(distances.len(), 2);
        assert!((distances[0] - distance).abs() < 1e-3, "{shape:?} {hits:?}");
        assert!((distances[1] - second).abs() < 1e-3, "{shape:?} {hits:?}");
        assert!(hits[1].point.abs_diff_eq(vec3(4.5, 0.0, 0.0), 1e-3));

        // From inside of the first one.
        let from = vec2(2.0, 0.0);
        let hit = Physics2D::cast(world, shape, from, Vec2::X, 10.0, all).unwrap();
        assert_eq!((hit.object, hit.distance), (left.raw(), 0.0));
        assert_eq!(hit.normal, Vec3::NEG_X);
        let hit = Physics2D::cast(world, shape, from, Vec2::X, 10.0, outside).unwrap();
        assert_eq!(hit.object, right.raw());
        let hits = Physics2D::cast_all(world, shape, from, Vec2::X, 10.0, outside);
        assert_eq!(hits.len(), 1);
        // Often used to find what the player has clicked.
        let hit = Physics2D::cast(world, shape, from, Vec2::ZERO, f32::INFINITY, all).unwrap();
        assert_eq!(hit.object, left.raw());
        assert_eq!(Physics2D::overlap(world, shape, from, all).len(), 1);
        assert_eq!(Physics2D::overlap(world, shape, from, solid).len(), 0);
    }
    let layer = QueryOptions2D {
        layers: 1 << 4,
        ..all
    };
    let wide = QueryShape2D::Circle { radius: 9.0 };
    assert_eq!(Physics2D::overlap(world, wide, Vec2::ZERO, all).len(), 2);
    assert_eq!(Physics2D::overlap(world, wide, Vec2::ZERO, layer).len(), 1);
}

#[test]
fn forces_move_objects() {
    let mut scene = scene();
    let id = add_body(&mut scene, BOX, Vec2::ZERO);
    scene.edit_component(id, |body: &mut Rigidbody2D| {
        body.mass = 2.0;
        body.gravity_scale = 0.0;
        body.angular_drag = 0.0;
    });
    start(&mut scene);
    let force = |scene: &mut Scene, force: Vec2, mode: i32| {
        call(
            scene,
            id,
            "add_force",
            &[&|b| force.write(b), &|b| mode.write(b)],
        );
    };
    force(&mut scene, vec2(6.0, 0.0), 1);
    assert!(velocity(&mut scene, id).abs_diff_eq(vec2(3.0, 0.0), 1e-4));
    force(&mut scene, vec2(0.0, 100.0), 0);
    assert!(velocity(&mut scene, id).abs_diff_eq(vec2(3.0, 1.0), 1e-4));
    run(&mut scene, 1.0);
    assert!(position(&scene, id).abs_diff_eq(vec2(3.0, 1.0), 1e-3));

    // Degrees per second, counterclockwise.
    call(
        &mut scene,
        id,
        "set_angular_velocity",
        &[&|b| 90_f32.write(b)],
    );
    run(&mut scene, 1.0);
    assert!(
        (angle(&scene, id) - 90.0).abs() < 0.1,
        "{}",
        angle(&scene, id)
    );
    let bytes = call(&mut scene, id, "get_angular_velocity", &[]);
    assert!((f32::read(&mut bytes.as_slice()).unwrap() - 90.0).abs() < 1e-3);
}

#[test]
fn bodies_can_be_moved_to_a_position() {
    let mut scene = scene();
    let kinematic = add_body(&mut scene, BOX, Vec2::ZERO);
    scene.edit_component(kinematic, |body: &mut Rigidbody2D| {
        body.body_type = RigidbodyType2D::Kinematic;
    });
    scene.edit_component(kinematic, |collider: &mut BoxCollider2D| {
        collider.offset = vec2(2.0, 0.0);
    });
    let dynamic = add_body(&mut scene, BOX, vec2(0.0, 20.0));
    add(&mut scene, BOX, vec2(3.0, 20.0));
    start(&mut scene);
    let go = |scene: &mut Scene, id, to: Vec2| {
        call(scene, id, "move_position", &[&|b| to.write(b)]);
    };
    // Its velocity moves it, and is still there afterwards.
    let speed = vec2(1.0, 0.0);
    call(
        &mut scene,
        kinematic,
        "set_velocity",
        &[&|b| speed.write(b)],
    );
    run(&mut scene, 1.0);
    assert!(position(&scene, kinematic).abs_diff_eq(speed, 1e-4));
    go(&mut scene, kinematic, vec2(1.0, 3.0));
    call(
        &mut scene,
        kinematic,
        "move_rotation",
        &[&|b| 30_f32.write(b)],
    );
    run(&mut scene, DELTA);
    let at = position(&scene, kinematic);
    assert!(at.abs_diff_eq(vec2(1.0, 3.0), 1e-3), "{at}");
    let turned = angle(&scene, kinematic);
    assert!((turned - 30.0).abs() < 1e-2, "{turned}");
    assert_eq!(velocity(&mut scene, kinematic), speed);

    // Others are stopped by what is in the way, and do not fall meanwhile.
    for step in 1..=100 {
        go(&mut scene, dynamic, vec2(step as f32 * 0.05, 20.0));
        run(&mut scene, DELTA);
    }
    let at = position(&scene, dynamic);
    assert!((at - vec2(2.0, 20.0)).abs().max_element() < 0.1, "{at}");
    run(&mut scene, 1.0);
    assert!(position(&scene, dynamic).y < 19.0);
}

#[test]
fn static_and_frozen_bodies_stay() {
    let mut scene = scene();
    let fixed = add_body(&mut scene, BOX, Vec2::ZERO);
    scene.edit_component(fixed, |body: &mut Rigidbody2D| {
        body.body_type = RigidbodyType2D::Static;
    });
    let frozen = add_body(&mut scene, BOX, vec2(5.0, 0.0));
    scene.edit_component(frozen, |body: &mut Rigidbody2D| {
        body.freeze_position_y = true;
        body.freeze_rotation = true;
    });
    // Hits the edge of the first one.
    let falling = add_body(&mut scene, BOX, vec2(0.4, 2.0));
    start(&mut scene);
    let speed = vec2(1.0, 0.0);
    for id in [fixed, frozen] {
        call(&mut scene, id, "set_velocity", &[&|b| speed.write(b)]);
        call(
            &mut scene,
            id,
            "add_torque",
            &[&|b| 5_f32.write(b), &|b| 1_i32.write(b)],
        );
    }
    run(&mut scene, 1.0);
    assert_eq!(position(&scene, fixed), Vec2::ZERO);
    assert!(position(&scene, frozen).abs_diff_eq(vec2(6.0, 0.0), 1e-3));
    assert_eq!(angle(&scene, frozen), 0.0);
    assert!((position(&scene, falling).y - 1.0).abs() < 0.02);

    // Changes its kind while the game runs.
    scene.edit_component(fixed, |body: &mut Rigidbody2D| {
        body.body_type = RigidbodyType2D::Dynamic;
    });
    run(&mut scene, 1.0);
    assert!(position(&scene, fixed).y < -4.0);
}

#[test]
fn turning_a_character_around_keeps_its_contacts() {
    let mut scene = scene();
    add_ground(&mut scene);
    let player = add_body(&mut scene, CAPSULE, vec2(0.0, 0.5));
    scene.add_script(player, "Listener");
    let hand = scene.create("Hand", Some(player));
    scene.add_component(hand, CIRCLE);
    scene.edit_component(hand, |t: &mut Transform| t.position.x = 1.0);
    scene.edit_component(hand, |collider: &mut CircleCollider2D| {
        collider.is_trigger = true;
        collider.radius = 0.1;
    });
    start(&mut scene);
    run(&mut scene, 0.5);
    let overlap = |scene: &mut Scene, x: f32| {
        let circle = QueryShape2D::Circle { radius: 0.05 };
        let options = QueryOptions2D::default();
        !Physics2D::overlap(scene.world_mut(), circle, vec2(x, 0.5), options).is_empty()
    };
    assert!(overlap(&mut scene, 1.0) && !overlap(&mut scene, -1.0));
    let mut mirrored = |edit: &dyn Fn(&mut Transform)| {
        scene.edit_component(player, |t: &mut Transform| edit(t));
        let messages = run(&mut scene, 0.1);
        assert!(
            messages
                .iter()
                .all(|m| m.kind == MessageKind::CollisionStay2D),
            "{messages:?}"
        );
        (overlap(&mut scene, 1.0), overlap(&mut scene, -1.0))
    };
    assert_eq!(mirrored(&|t| t.scale.x = -1.0), (false, true));
    assert_eq!(mirrored(&|t| t.scale.x = 1.0), (true, false));
    assert_eq!(mirrored(&|t| t.rotation.y = 180.0), (false, true));
    // Physics leaves the other axes as they are, also when the object turns.
    call(&mut scene, player, "move_rotation", &[&|b| 20_f32.write(b)]);
    run(&mut scene, DELTA);
    let up = scene.world_matrix(player).y_axis;
    let expected = 20_f32.to_radians();
    assert!((up.x + expected.sin()).abs() < 1e-3, "{up}");
    let right = scene.world_matrix(player).x_axis;
    assert!((right.x + expected.cos()).abs() < 1e-3, "{right}");
}

#[test]
fn movement_is_shown_between_steps() {
    let mut scene = scene();
    let parent = scene.create("Parent", None);
    scene.edit_component(parent, |t: &mut Transform| {
        t.position = vec3(100.0, 0.0, 5.0);
        t.rotation.z = 90.0;
    });
    let id = add_body(&mut scene, BOX, Vec2::ZERO);
    scene.move_to(id, Some(parent), None);
    scene.edit_component(id, |body: &mut Rigidbody2D| body.gravity_scale = 0.0);
    let before = position(&scene, id);
    start(&mut scene);
    let speed = vec2(10.0, 0.0);
    call(&mut scene, id, "set_velocity", &[&|b| speed.write(b)]);
    for step in 0..50 {
        Physics2D::step(scene.world_mut(), false);
        for fraction in [0.0, 0.5] {
            Physics2D::show(scene.world_mut(), fraction);
            let x = position(&scene, id).x - before.x;
            let expected = (step as f32 + fraction) * DELTA * speed.x;
            assert!((x - expected).abs() < 1e-3, "{x} instead of {expected}");
        }
    }
    let z = scene.world_matrix(id).w_axis.z;
    assert!(z.abs() < 1e-3 || (z - 5.0).abs() < 1e-3, "{z}");
    // Scripts see the last step, and can move the object.
    Physics2D::hide_interpolation(scene.world_mut());
    assert!((position(&scene, id).x - before.x - 10.0).abs() < 1e-3);
    scene.edit_component(id, |t: &mut Transform| t.position = Vec3::ZERO);
    run(&mut scene, DELTA);
    let expected = vec2(100.0 + speed.x * DELTA, 0.0);
    assert!(position(&scene, id).abs_diff_eq(expected, 1e-3));
}

#[test]
fn nested_bodies_move_on_their_own() {
    let mut scene = scene();
    let outer = add_body(&mut scene, BOX, Vec2::ZERO);
    let inner = add_body(&mut scene, BOX, vec2(3.0, 0.0));
    scene.move_to(inner, Some(outer), None);
    scene.edit_component(inner, |body: &mut Rigidbody2D| body.gravity_scale = 0.0);
    start(&mut scene);
    run(&mut scene, 1.0);
    assert!(position(&scene, outer).y < -4.0);
    assert!(position(&scene, inner).abs_diff_eq(vec2(3.0, 0.0), 1e-3));
}
