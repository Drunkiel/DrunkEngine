use engine_scene::{
    ObjectId, Scene,
    components::Transform,
    glam::vec3,
    ik::{CHAIN_IK, FOOT_IK, LOOK_AT_IK, TWO_BONE_IK},
};

use super::*;
use crate::{ScriptDefaults, tests::Game};

fn nothing(_: &mut World, _: GroundQuery) -> Option<(Vec3, Vec3)> {
    None
}

/// Objects below each other, each one meter from the one before.
fn chain(scene: &mut Scene, parent: ObjectId, step: Vec3, count: usize) -> Vec<ObjectId> {
    let mut bones = Vec::new();
    let mut above = parent;
    for index in 0..count {
        above = scene.create(&format!("Bone {index}"), Some(above));
        let place = if index == 0 { Vec3::ZERO } else { step };
        scene.edit_component(above, |t: &mut Transform| t.position = place);
        bones.push(above);
    }
    bones
}

fn place(scene: &mut Scene, name: &str, position: Vec3) -> ObjectId {
    let id = scene.create(name, None);
    scene.edit_component(id, |t: &mut Transform| t.position = position);
    id
}

fn position(scene: &Scene, id: ObjectId) -> Vec3 {
    scene.world_matrix(id).w_axis.truncate()
}

fn reference(id: ObjectId) -> ObjectReference {
    ObjectReference::new(Some(id))
}

/// One frame without animations.
fn frame(scene: &mut Scene, ground: FindGround) {
    Ik::restore(scene.world_mut());
    Ik::prepare(scene);
    Ik::solve(scene, 0.1, ground);
}

#[test]
fn arms_follow_a_target() {
    let mut game = Game::new();
    let scene = &mut game.scene;
    let bones = chain(scene, game.root, vec3(0.0, -1.0, 0.0), 3);
    scene.edit_component(game.root, |t: &mut Transform| {
        t.rotation.y = 30.0;
        t.scale = Vec3::splat(2.0);
    });
    let target = place(scene, "Target", vec3(1.0, -2.0, 1.5));
    scene.edit_component(target, |t: &mut Transform| t.rotation.z = 90.0);
    scene.add_component(game.root, TWO_BONE_IK);
    scene.edit_component(game.root, |ik: &mut TwoBoneIK| {
        ik.tip = reference(bones[2]);
        ik.target = reference(target);
        ik.rotation_weight = 1.0;
    });
    Animators::start(scene, ScriptDefaults::default());
    for _ in 0..3 {
        frame(scene, &mut nothing);
        assert!(position(scene, bones[2]).distance(vec3(1.0, -2.0, 1.5)) < 1e-2);
        let rotation = |id| Transform::world_rotation(scene.world(), scene.entity(id).unwrap());
        assert!(rotation(bones[2]).angle_between(rotation(target)) < 1e-2);
    }
    // With half of the weight, half of the way.
    scene.edit_component(game.root, |ik: &mut TwoBoneIK| ik.position_weight = 0.5);
    frame(scene, &mut nothing);
    let half = vec3(0.5, -3.0, 0.75);
    assert!(position(scene, bones[2]).distance(half) < 1e-2);
    // What a script changes afterwards is kept.
    scene.edit_component(bones[0], |t: &mut Transform| {
        t.rotation = vec3(10.0, 0.0, 0.0)
    });
    Ik::restore(scene.world_mut());
    let rotation = |id| scene.component::<Transform>(id).unwrap().rotation;
    assert_eq!(rotation(bones[0]), vec3(10.0, 0.0, 0.0));
    assert_eq!(rotation(bones[1]), Vec3::ZERO);
}

#[test]
fn chains_and_heads_follow_targets() {
    let mut game = Game::new();
    let scene = &mut game.scene;
    let bones = chain(scene, game.root, vec3(0.0, 1.0, 0.0), 6);
    let target = place(scene, "Target", vec3(1.0, 2.0, 2.0));
    scene.add_component(game.root, CHAIN_IK);
    scene.edit_component(game.root, |ik: &mut ChainIK| {
        ik.tip = reference(bones[5]);
        ik.target = reference(target);
        ik.chain_length = 5;
        ik.iterations = 50;
    });
    // Its axes are different, but it looks forward.
    let neck = scene.create("Neck", Some(game.root));
    let head = scene.create("Head", Some(neck));
    scene.edit_component(neck, |t: &mut Transform| t.rotation = vec3(20.0, 70.0, 5.0));
    scene.edit_component(head, |t: &mut Transform| t.rotation = vec3(0.0, 0.0, 45.0));
    let forward = |scene: &Scene| {
        let rotation = Transform::world_rotation(scene.world(), scene.entity(head).unwrap());
        let start = Quat::from_euler(
            engine_scene::glam::EulerRot::YXZ,
            70.0_f32.to_radians(),
            20.0_f32.to_radians(),
            5.0_f32.to_radians(),
        ) * Quat::from_rotation_z(45.0_f32.to_radians());
        rotation * start.inverse() * Vec3::Z
    };
    scene.add_component(game.root, LOOK_AT_IK);
    scene.edit_component(game.root, |ik: &mut LookAtIK| {
        ik.bone = reference(head);
        ik.target = reference(target);
    });
    Animators::start(scene, ScriptDefaults::default());
    for _ in 0..3 {
        frame(scene, &mut nothing);
        assert!(position(scene, bones[5]).distance(vec3(1.0, 2.0, 2.0)) < 2e-2);
        let wanted = vec3(1.0, 2.0, 2.0).normalize();
        assert!(forward(scene).distance(wanted) < 1e-2, "{}", forward(scene));
    }
    // Both bones have turned.
    assert_ne!(
        scene.component::<Transform>(neck).unwrap().rotation,
        vec3(20.0, 70.0, 5.0)
    );
    scene.edit_component(target, |t: &mut Transform| {
        t.position = vec3(3.0, 0.0, -1.0)
    });
    frame(scene, &mut nothing);
    let angle = forward(scene).angle_between(Vec3::Z).to_degrees();
    assert!((angle - 80.0).abs() < 0.5, "{angle}");
}

#[test]
fn feet_stand_on_stairs() {
    let mut game = Game::new();
    let scene = &mut game.scene;
    let hips = place(scene, "Hips", vec3(0.0, 2.0, 0.0));
    scene.move_to(hips, Some(game.root), None);
    let mut feet = Vec::new();
    for side in [-0.2, 0.2] {
        let leg = scene.create("Leg", Some(hips));
        scene.edit_component(leg, |t: &mut Transform| t.position.x = side);
        feet.push(chain(scene, leg, vec3(0.0, -1.0, 0.0), 3)[2]);
    }
    scene.add_component(game.root, FOOT_IK);
    scene.edit_component(game.root, |ik: &mut FootIK| {
        ik.left_foot = reference(feet[0]);
        ik.right_foot = reference(feet[1]);
        ik.hips = reference(hips);
        ik.speed = 0.0;
    });
    scene.edit_component(game.root, |t: &mut Transform| t.position.y = 5.0);
    Animators::start(scene, ScriptDefaults::default());
    let normal = vec3(0.0, 1.0, -0.2).normalize();
    let mut stairs = |_: &mut World, query: GroundQuery| {
        assert_eq!((query.origin.y, query.max_distance), (5.5, 1.0));
        let height = if query.origin.x < -0.1 { 4.7 } else { 5.0 };
        let normal = if height < 5.0 { normal } else { Vec3::Y };
        Some((Vec3::new(query.origin.x, height, query.origin.z), normal))
    };
    for _ in 0..3 {
        frame(scene, &mut stairs);
        assert!((position(scene, hips).y - 6.7).abs() < 1e-3);
        assert!((position(scene, feet[0]).y - 4.7).abs() < 1e-2);
        assert!((position(scene, feet[1]).y - 5.0).abs() < 1e-2);
        let up = |id| {
            let entity = scene.entity(id).unwrap();
            Transform::world_rotation(scene.world(), entity) * Vec3::Y
        };
        assert!(up(feet[0]).distance(normal) < 1e-2);
        assert!(up(feet[1]).distance(Vec3::Y) < 1e-2);
    }
    // In the air, the feet stay as in the animation.
    frame(scene, &mut nothing);
    assert!((position(scene, hips).y - 7.0).abs() < 1e-3);
    let mut deep = |_: &mut World, query: GroundQuery| {
        Some((Vec3::new(query.origin.x, 4.6, query.origin.z), Vec3::Y))
    };
    frame(scene, &mut deep);
    assert!((position(scene, feet[0]).y - 5.0).abs() < 1e-2);
}
