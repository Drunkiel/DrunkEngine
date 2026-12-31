//! Persons with different skeletons, and how animations move them.

use std::{fs, path::Path};

use engine_scene::{
    ObjectId,
    animation::{ANIMATOR, Animator},
    assets::{Assets, AvatarReference, ControllerReference},
    components::Transform,
    engine_assets::{
        AssetId, AssetLibrary,
        animation::{
            AnimationType, ClipReference, ControllerData, HumanBone, Motion, RootSettings, State,
            Transition, TransitionSource, TransitionTarget,
        },
    },
    glam::{Affine3A, EulerRot, Quat, Vec3, vec3},
    models,
};
use serde_json::{Value, json};

use crate::{AnimationOutput, Animators, ClipPreview, ScriptDefaults, tests::Game};

/// Names of the bones, those of the ones above them, and where they are.
type Bones = Vec<(&'static str, &'static str, Vec3)>;

fn mixamo() -> Bones {
    let mut bones = vec![
        ("mixamorig:Hips", "", vec3(0.0, 1.0, 0.0)),
        ("mixamorig:Spine", "mixamorig:Hips", vec3(0.0, 1.2, 0.0)),
        ("mixamorig:Head", "mixamorig:Spine", vec3(0.0, 1.6, 0.0)),
    ];
    let left = [
        ("mixamorig:LeftArm", "mixamorig:Spine", vec3(0.2, 1.5, 0.0)),
        (
            "mixamorig:LeftForeArm",
            "mixamorig:LeftArm",
            vec3(0.5, 1.5, 0.0),
        ),
        (
            "mixamorig:LeftHand",
            "mixamorig:LeftForeArm",
            vec3(0.8, 1.5, 0.0),
        ),
        ("mixamorig:LeftUpLeg", "mixamorig:Hips", vec3(0.1, 1.0, 0.0)),
        (
            "mixamorig:LeftLeg",
            "mixamorig:LeftUpLeg",
            vec3(0.1, 0.5, 0.0),
        ),
        (
            "mixamorig:LeftFoot",
            "mixamorig:LeftLeg",
            vec3(0.1, 0.0, 0.0),
        ),
    ];
    let right = [
        ("mixamorig:RightArm", "mixamorig:Spine"),
        ("mixamorig:RightForeArm", "mixamorig:RightArm"),
        ("mixamorig:RightHand", "mixamorig:RightForeArm"),
        ("mixamorig:RightUpLeg", "mixamorig:Hips"),
        ("mixamorig:RightLeg", "mixamorig:RightUpLeg"),
        ("mixamorig:RightFoot", "mixamorig:RightLeg"),
    ];
    bones.extend(left);
    let mirrored = left.iter().map(|(_, _, p)| *p * vec3(-1.0, 1.0, 1.0));
    bones.extend(right.iter().zip(mirrored).map(|((a, b), p)| (*a, *b, p)));
    bones
}

/// Twice as large, with an additional bone at the ground and arms that hang down a little.
fn unreal() -> Bones {
    let down = vec3(0.42, -0.42, 0.0);
    let mut bones = vec![
        ("root", "", Vec3::ZERO),
        ("pelvis", "root", vec3(0.0, 2.0, 0.0)),
        ("spine_01", "pelvis", vec3(0.0, 2.3, 0.0)),
        ("head", "spine_01", vec3(0.0, 3.2, 0.0)),
    ];
    let arm = vec3(0.4, 3.0, 0.0);
    let left = [
        ("upperarm_l", "spine_01", arm),
        ("lowerarm_l", "upperarm_l", arm + down),
        ("hand_l", "lowerarm_l", arm + down * 2.0),
        ("thigh_l", "pelvis", vec3(0.2, 2.0, 0.0)),
        ("calf_l", "thigh_l", vec3(0.2, 1.0, 0.0)),
        ("foot_l", "calf_l", vec3(0.2, 0.0, 0.0)),
    ];
    let right = [
        ("upperarm_r", "spine_01"),
        ("lowerarm_r", "upperarm_r"),
        ("hand_r", "lowerarm_r"),
        ("thigh_r", "pelvis"),
        ("calf_r", "thigh_r"),
        ("foot_r", "calf_r"),
    ];
    bones.extend(left);
    let mirrored = left.iter().map(|(_, _, p)| *p * vec3(-1.0, 1.0, 1.0));
    bones.extend(right.iter().zip(mirrored).map(|((a, b), p)| (*a, *b, p)));
    bones
}

/// What a clip does: the movement of the first bone, and by how many degrees one is turned
/// around the Z axis.
struct Movement {
    name: &'static str,
    /// Where the hips are at the end.
    hips: Vec3,
    turned: (&'static str, f32),
    /// By how many degrees the hips turn around the vertical axis.
    heading: f32,
}

/// Writes a glTF file. `axes` turns the axes of all bones, which nobody can see.
fn write_model(path: &Path, bones: &Bones, axes: Quat, movements: &[Movement]) {
    let index_of = |name: &str| bones.iter().position(|bone| bone.0 == name);
    let place = |index: usize| {
        let (_, parent, position) = bones[index];
        let turn = if parent.is_empty() {
            Quat::IDENTITY
        } else {
            axes
        };
        Affine3A::from_rotation_translation(turn, position)
    };
    let local = |index: usize| match index_of(bones[index].1) {
        Some(parent) => place(parent).inverse() * place(index),
        None => place(index),
    };
    let nodes: Vec<Value> = (0..bones.len())
        .map(|index| {
            let (_, rotation, position) = local(index).to_scale_rotation_translation();
            let children: Vec<_> = (0..bones.len())
                .filter(|child| index_of(bones[*child].1) == Some(index))
                .collect();
            let mut node = json!({
                "name": bones[index].0,
                "translation": position.to_array(),
                "rotation": rotation.to_array(),
            });
            if !children.is_empty() {
                node["children"] = json!(children);
            }
            node
        })
        .collect();

    let mut bytes = Vec::new();
    let mut views = Vec::new();
    let mut accessors = Vec::new();
    let mut add = |values: &[f32], kind: &str, size: usize| {
        views.push(json!({
            "buffer": 0, "byteOffset": bytes.len(), "byteLength": values.len() * 4,
        }));
        accessors.push(json!({
            "bufferView": views.len() - 1, "componentType": 5126, "count": values.len() / size,
            "type": kind, "min": [0.0], "max": [1.0],
        }));
        bytes.extend(values.iter().flat_map(|value| value.to_le_bytes()));
        accessors.len() - 1
    };
    let times: Vec<f32> = (0..=20).map(|step| step as f32 / 20.0).collect();
    let animations: Vec<Value> = movements
        .iter()
        .map(|movement| {
            let hips = bones
                .iter()
                .position(|bone| bone.0.ends_with("Hips") || bone.0 == "pelvis")
                .unwrap();
            let bone = index_of(movement.turned.0).unwrap();
            let mut positions = Vec::new();
            let mut headings = Vec::new();
            let mut rotations = Vec::new();
            for time in &times {
                let heading = Quat::from_rotation_y((movement.heading * time).to_radians());
                let (_, rotation, position) = local(hips).to_scale_rotation_translation();
                positions.extend((position + movement.hips * *time).to_array());
                headings.extend((heading * rotation).to_array());
                // Around the axes of the file.
                let above = Quat::from_affine3a(&place(index_of(bones[bone].1).unwrap()));
                let own = Quat::from_affine3a(&place(bone));
                let turn = Quat::from_rotation_z((movement.turned.1 * time).to_radians());
                rotations.extend((above.inverse() * turn * own).to_array());
            }
            let input = add(&times, "SCALAR", 1);
            let tracks = [
                (hips, "translation", add(&positions, "VEC3", 3)),
                (hips, "rotation", add(&headings, "VEC4", 4)),
                (bone, "rotation", add(&rotations, "VEC4", 4)),
            ];
            let samplers: Vec<_> = tracks
                .iter()
                .map(|track| json!({"input": input, "output": track.2}))
                .collect();
            let channels: Vec<_> = tracks
                .iter()
                .enumerate()
                .map(|(sampler, (node, path, _))| {
                    json!({"sampler": sampler, "target": {"node": node, "path": path}})
                })
                .collect();
            json!({"name": movement.name, "samplers": samplers, "channels": channels})
        })
        .collect();
    let bin = path.with_extension("bin");
    let mut file = json!({
        "asset": {"version": "2.0"},
        "scenes": [{"nodes": [0]}],
        "nodes": nodes,
    });
    if !animations.is_empty() {
        file["animations"] = json!(animations);
        file["accessors"] = json!(accessors);
        file["bufferViews"] = json!(views);
        file["buffers"] = json!([{
            "byteLength": bytes.len(), "uri": bin.file_name().unwrap().to_str().unwrap(),
        }]);
    }
    fs::write(bin, bytes).unwrap();
    fs::write(path, file.to_string()).unwrap();
}

/// A small person with clips, and a large one without any.
struct Persons {
    game: Game,
    small: ObjectId,
    large: ObjectId,
    model: AssetId,
}

impl Persons {
    fn new(root: RootSettings, loops: bool) -> Self {
        let mut game = Game::new();
        let movements = [
            Movement {
                name: "Walk",
                hips: vec3(0.0, 0.0, 1.0),
                turned: ("mixamorig:LeftArm", 80.0),
                heading: 0.0,
            },
            Movement {
                name: "Turn",
                hips: vec3(0.0, 0.5, 0.0),
                turned: ("mixamorig:LeftArm", -30.0),
                heading: 90.0,
            },
        ];
        let small = game.folder.join("Small.gltf");
        write_model(&small, &mixamo(), Quat::IDENTITY, &movements);
        let large = game.folder.join("Large.gltf");
        let axes = Quat::from_euler(EulerRot::XYZ, 1.0, 0.5, -2.0);
        write_model(&large, &unreal(), axes, &[]);
        game.library = AssetLibrary::open(game.folder.clone());
        let ids = [&small, &large].map(|path| {
            let model = game.library.model_at(path).unwrap();
            let mut settings = model.settings.clone();
            settings.animation_type = AnimationType::Humanoid;
            for name in ["Walk", "Turn"] {
                settings.root_motion.insert(name.to_owned(), root);
                if loops {
                    settings.looped_clips.insert(name.to_owned());
                }
            }
            game.library.set_model_settings(path, settings).unwrap();
            game.library.model_at(path).unwrap().id
        });
        let world = game.scene.world_mut();
        world.insert_resource(Assets::new(game.library.clone()));
        let [small, large] = ids.map(|id| models::create(&mut game.scene, id, None).unwrap());
        Self {
            game,
            small,
            large,
            model: ids[0],
        }
    }

    fn clip(&self, name: &str) -> ClipReference {
        let model = self.game.library.model(self.model).unwrap();
        let clips = &model.data().unwrap().clips;
        let clip = clips.iter().find(|clip| clip.asset.name == name).unwrap();
        ClipReference {
            asset: self.model,
            clip: clip.id,
        }
    }

    fn play(&mut self, name: &str, applies: bool) {
        let data = ControllerData::with_clip("Move", self.clip(name));
        self.play_controller(&data, applies);
    }

    fn play_controller(&mut self, data: &ControllerData, applies: bool) {
        let path = self.game.folder.join("Move.controller");
        let id = self.game.library.write_asset(&path, data).unwrap();
        let assets = Assets::new(self.game.library.clone());
        self.game.scene.world_mut().insert_resource(assets);
        for person in [self.small, self.large] {
            self.game.scene.edit_component(person, |a: &mut Animator| {
                a.controller = ControllerReference(id);
                a.apply_root_motion = applies;
            });
        }
        Animators::start(&mut self.game.scene, ScriptDefaults::default());
    }

    fn update(&mut self, delta: f32) -> AnimationOutput {
        self.game.update(delta)
    }

    fn bone(&self, person: ObjectId, bone: HumanBone) -> Vec3 {
        let scene = &self.game.scene;
        let animator = scene.component::<Animator>(person).unwrap();
        let assets = scene.world().resource::<Assets>();
        let avatar = assets.avatar(animator.avatar.0).unwrap();
        let name = &avatar.node(bone).unwrap().name;
        let mut objects = scene.descendants(Some(person)).into_iter();
        let id = objects.find(|id| scene.object(*id).unwrap().name == *name);
        scene.world_matrix(id.unwrap()).w_axis.truncate()
    }

    fn direction(&self, person: ObjectId, from: HumanBone, to: HumanBone) -> Vec3 {
        (self.bone(person, to) - self.bone(person, from)).normalize()
    }

    fn assert_same_pose(&self) {
        use HumanBone::*;
        for (from, to) in [
            (LeftUpperArm, LeftLowerArm),
            (LeftLowerArm, LeftHand),
            (RightUpperArm, RightLowerArm),
            (LeftUpperLeg, LeftLowerLeg),
            (LeftLowerLeg, LeftFoot),
            (LeftUpperLeg, RightUpperLeg),
        ] {
            let [small, large] =
                [self.small, self.large].map(|person| self.direction(person, from, to));
            assert!(
                small.abs_diff_eq(large, 1e-2),
                "{from:?} points to {small} and {large}"
            );
        }
    }
}

const IN_PLACE: RootSettings = RootSettings {
    keep_rotation: true,
    keep_height: true,
    keep_position: true,
};

const MOVING: RootSettings = RootSettings {
    keep_rotation: false,
    keep_height: false,
    keep_position: false,
};

#[test]
fn persons_play_the_animations_of_others() {
    let mut persons = Persons::new(IN_PLACE, false);
    let animator = persons.game.scene.component::<Animator>(persons.large);
    assert_ne!(animator.unwrap().avatar, AvatarReference(0));
    persons.play("Walk", false);
    let hips = HumanBone::Hips;
    persons.update(0.0);
    persons.assert_same_pose();
    let start = [persons.small, persons.large].map(|person| persons.bone(person, hips));
    // Its own arms hang down, but the animation begins with a T-pose.
    assert!(start[1].abs_diff_eq(vec3(0.0, 2.0, 0.0), 1e-3), "{start:?}");
    persons.update(0.5);
    persons.assert_same_pose();
    let arm = persons.direction(
        persons.large,
        HumanBone::LeftUpperArm,
        HumanBone::LeftLowerArm,
    );
    assert!((arm.y - 40.0_f32.to_radians().sin()).abs() < 1e-2, "{arm}");
    // Steps of someone twice as tall are twice as long.
    let small = persons.bone(persons.small, hips) - start[0];
    let large = persons.bone(persons.large, hips) - start[1];
    assert!((small.length() - 0.5).abs() < 1e-3, "{small}");
    assert!(large.abs_diff_eq(small * 2.0, 1e-3), "{large}");

    persons.play("Turn", false);
    persons.update(0.0);
    persons.update(0.7);
    persons.assert_same_pose();
}

#[test]
fn clips_can_be_looked_at_on_another_person() {
    let mut persons = Persons::new(RootSettings::default(), false);
    let reference = persons.clip("Walk");
    let clip = persons.game.library.clip(reference).unwrap().clone();
    let scene = &mut persons.game.scene;
    let before = scene.snapshot();
    let entity = scene.entity(persons.large).unwrap();
    let mut preview = ClipPreview::new(scene, entity, clip);
    preview.show(scene, 1.0);
    let hips = persons.bone(persons.large, HumanBone::Hips);
    assert!((hips.z.abs() - 2.0).abs() < 1e-3, "{hips}");
    preview.restore(&mut persons.game.scene);
    assert!(persons.game.scene.snapshot() == before);
}

#[test]
fn the_movement_of_the_hips_moves_the_character() {
    let mut persons = Persons::new(RootSettings::default(), true);
    persons.play("Walk", true);
    persons
        .game
        .scene
        .edit_component(persons.small, |t: &mut Transform| {
            t.rotation.y = 90.0;
            t.scale = Vec3::splat(3.0);
        });
    let start = persons.bone(persons.large, HumanBone::Hips);
    let output = persons.update(0.25);
    let [small, large] = output.motions[..] else {
        panic!("{:?}", output.motions);
    };
    assert_eq!((small.object, large.object), (persons.small, persons.large));
    assert!(small.is_applied && !small.moves_height);
    // The pose stays where the object is.
    let hips = persons.bone(persons.large, HumanBone::Hips);
    assert!(hips.abs_diff_eq(start, 1e-3), "{hips}");
    let forward = large.position.z.signum();
    assert!(
        large
            .position
            .abs_diff_eq(vec3(0.0, 0.0, 0.5 * forward), 1e-3)
    );
    assert!(
        small
            .position
            .abs_diff_eq(vec3(0.75 * forward, 0.0, 0.0), 1e-3)
    );
    assert!(small.rotation.abs_diff_eq(Quat::IDENTITY, 1e-3));

    // Two and a half times through the clip.
    let output = persons.update(2.5);
    assert!((output.motions[1].position.z * forward - 5.0).abs() < 1e-3);
    // And back again.
    persons
        .game
        .scene
        .edit_component(persons.large, |a: &mut Animator| a.speed = -1.0);
    let output = persons.update(1.5);
    assert!((output.motions[1].position.z * forward + 3.0).abs() < 1e-3);
}

#[test]
fn turns_and_jumps_move_the_character_if_they_should() {
    let mut persons = Persons::new(MOVING, false);
    persons.play("Turn", true);
    persons.update(0.0);
    let start = persons.bone(persons.small, HumanBone::Hips);
    let mut turned = Quat::IDENTITY;
    let mut height = 0.0;
    for _ in 0..12 {
        let motion = persons.update(0.1).motions[0];
        turned = motion.rotation * turned;
        height += motion.position.y;
        assert!(motion.moves_height);
    }
    // It stays at the end after one second.
    assert!((height - 0.5).abs() < 1e-3, "{height}");
    let angle = turned.angle_between(Quat::IDENTITY).to_degrees();
    assert!((angle - 90.0).abs() < 0.1, "{angle}");
    // Nothing of it is left in the pose.
    let hips = persons.bone(persons.small, HumanBone::Hips);
    assert!(hips.abs_diff_eq(start, 1e-3));
    let legs = persons.direction(
        persons.small,
        HumanBone::LeftUpperLeg,
        HumanBone::RightUpperLeg,
    );
    assert!(legs.x.abs() > 0.999, "{legs}");
}

#[test]
fn root_motion_is_mixed_during_transitions() {
    let mut persons = Persons::new(RootSettings::default(), true);
    let mut data = ControllerData::with_clip("Walk", persons.clip("Walk"));
    let layer = &mut data.layers[0];
    layer.states.push(State {
        id: 2,
        name: "Stand".to_owned(),
        motion: Motion::None,
        ..Default::default()
    });
    layer.transitions.push(Transition {
        from: TransitionSource::State(1),
        to: TransitionTarget::State(2),
        exit_time: 0.0,
        duration: 1.0,
        fixed_duration: true,
        ..Default::default()
    });
    persons.play_controller(&data, true);
    let distance = |output: AnimationOutput| output.motions[0].position.length();
    let full = distance(persons.update(0.1));
    assert!((full - 0.1).abs() < 1e-3);
    // Half of the way to the other state.
    persons.update(0.4);
    let half = distance(persons.update(0.1));
    assert!((half - 0.05).abs() < 2e-3, "{half}");
}

#[test]
fn generic_models_and_objects_have_root_motion_too() {
    // The bone that moves is chosen by its name.
    let mut persons = Persons::new(RootSettings::default(), false);
    let path = persons.game.folder.join("Small.gltf");
    let model = persons.game.library.model_at(&path).unwrap();
    let mut settings = model.settings.clone();
    settings.animation_type = AnimationType::Generic;
    persons
        .game
        .library
        .set_model_settings(&path, settings.clone())
        .unwrap();
    persons.play("Walk", true);
    assert!(persons.update(0.5).motions.is_empty());
    settings.root_node = "mixamorig:Spine".to_owned();
    persons
        .game
        .library
        .set_model_settings(&path, settings)
        .unwrap();
    persons.play("Walk", true);
    // The other one has no such bone.
    let output = persons.update(0.5);
    assert_eq!(output.motions.len(), 1);
    assert_eq!(output.motions[0].object, persons.small);

    // Curves of the object itself.
    let mut game = Game::new();
    let clip = game.move_clip("Slide", "", "x", 5.0, 7.0);
    game.scene
        .edit_component(game.root, |t: &mut Transform| t.position.x = 100.0);
    let data = ControllerData::with_clip("Slide", clip);
    game.start(&data);
    let output = game.update(0.5);
    assert!(output.motions.is_empty());
    assert_eq!(game.position(game.root).x, 6.0);
    game.scene
        .edit_component(game.root, |a: &mut Animator| a.apply_root_motion = true);
    let output = game.update(0.25);
    assert_eq!(game.position(game.root).x, 100.0);
    assert!((output.motions[0].position.x - 0.5).abs() < 1e-3);
    assert!(game.scene.has_component(game.root, ANIMATOR));
}
