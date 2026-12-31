//! Persons that are moved by their animations, by physics and by scripts at once, in the test
//! project for them. One test, because there is one .NET per process.

#![allow(clippy::unwrap_used, reason = "a failed test may panic")]

use std::{fs, path::Path, sync::Arc, thread, time::Duration, time::Instant};

use engine_animation::Animators;
use engine_game::{Game, GameSettings, engine_components};
use engine_input::{InputFrame, KeySet, key_number};
use engine_scene::{
    ObjectId, Scene, SceneFile,
    animation::Animator,
    assets::Assets,
    bevy_ecs::schedule::Schedule,
    components::{Time, Transform},
    engine_assets::AssetLibrary,
    glam::{Quat, Vec3},
    ik::{ChainIK, TwoBoneIK},
};
use engine_scripting::{ScriptStatus, engine_input};

const DELTA: f64 = 1.0 / 60.0;

/// Shows the messages of the scripts if the test fails.
struct Logger;

impl log::Log for Logger {
    fn enabled(&self, _metadata: &log::Metadata<'_>) -> bool {
        true
    }

    fn log(&self, record: &log::Record<'_>) {
        println!("[{}] {}", record.level(), record.args());
    }

    fn flush(&self) {}
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

struct Test {
    game: Game,
    scene: Scene,
}

impl Test {
    fn run(&mut self, seconds: f64, keys: &[&str]) {
        for frame in 0..(seconds / DELTA).round() as usize {
            let mut held = KeySet::default();
            for key in keys {
                held.insert(key_number(key).unwrap());
            }
            self.game.scripting.input.add(InputFrame {
                held,
                pressed: if frame == 0 { held } else { KeySet::default() },
                ..Default::default()
            });
            self.game.run_frame(&mut self.scene, DELTA);
        }
    }

    fn find(&self, root: Option<ObjectId>, name: &str) -> ObjectId {
        let objects = self.scene.descendants(root).into_iter();
        let mut found = objects.filter(|id| self.scene.object(*id).unwrap().name == name);
        found.next().unwrap_or_else(|| panic!("{name} is missing"))
    }

    fn place(&self, id: ObjectId) -> Vec3 {
        self.scene.world_matrix(id).w_axis.truncate()
    }

    /// The place of a bone of a person.
    fn bone(&self, person: &str, bone: &str) -> Vec3 {
        self.place(self.find(Some(self.find(None, person)), bone))
    }

    fn state(&self, person: &str) -> String {
        let id = self.find(None, person);
        let entity = self.scene.entity(id).unwrap();
        let (layers, _) = Animators::status(self.scene.world(), entity).unwrap();
        let layer = &layers[0];
        let next = layer.next.map(|(next, _)| next).or(layer.current).unwrap();
        let assets = self.scene.world().resource::<Assets>();
        let animator = self.scene.component::<Animator>(id).unwrap();
        let data = &assets.controller(animator.controller.0).unwrap().data;
        data.layers[0].full_name(data.layers[0].state(next.state).unwrap())
    }
}

#[test]
fn persons_walk_fight_and_reach() {
    log::set_logger(&Logger).unwrap();
    log::set_max_level(log::LevelFilter::Info);
    let root = std::env::temp_dir().join(format!("engine_animation_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test_projects/animation/humanoids")
        .canonicalize()
        .unwrap();
    copy(&source, &root);
    let assets = root.join("Assets");

    let mut scene = Scene::new(Arc::new(engine_components()));
    scene.world_mut().insert_resource(Time::default());
    let library = Assets::new(AssetLibrary::open(assets.clone()));
    scene.world_mut().insert_resource(library);
    let mut game = Game::new(Schedule::default(), false);
    game.set_settings(&mut scene, GameSettings::default());
    let registry = scene.registry().clone();
    game.scripting.open_project(&root, &registry);
    game.scripting.compile_changes();
    while game.scripting.status() == ScriptStatus::Compiling {
        thread::sleep(Duration::from_millis(20));
        game.scripting.poll(Instant::now());
    }
    let status = game.scripting.status();
    assert_eq!(status, ScriptStatus::Ready);
    let path = assets.join("Scenes/Main.scene");
    scene.load(&SceneFile::read(&path).unwrap());
    let before = scene.snapshot();
    game.start(&mut scene, Some(&path));
    let mut test = Test { game, scene };

    // They stand where they are, with arms down, although one was made with other bones.
    test.run(0.5, &[]);
    assert_eq!(test.state("Small"), "Base Layer.Move");
    for (person, z) in [("Small", 3.0), ("Tall", 3.0)] {
        let place = test.place(test.find(None, person));
        assert!(
            (place.z - z).abs() < 0.02 && place.y.abs() < 0.02,
            "{person}: {place}"
        );
    }
    let drop = |shoulder: Vec3, hand: Vec3| (shoulder - hand).normalize().y;
    assert!(drop(test.bone("Tall", "upperarm_l"), test.bone("Tall", "hand_l")) > 0.9);

    // The steps of the larger one are longer, by the ratio of their legs.
    let start = ["Small", "Tall"].map(|name| test.place(test.find(None, name)));
    test.run(1.5, &["W"]);
    let end = ["Small", "Tall"].map(|name| test.place(test.find(None, name)));
    let [small, tall] = [0, 1].map(|index| start[index].z - end[index].z);
    assert!((1.4..2.2).contains(&small), "{small}");
    assert!((tall / small - 1.15 / 0.75).abs() < 0.1, "{tall} {small}");
    // The bodies stay with the objects.
    let hips = test.bone("Tall", "pelvis");
    assert!((hips.z - end[1].z).abs() < 0.1, "{hips} {}", end[1]);

    // Walls stop them. Without keys they stand still.
    test.run(5.0, &["W"]);
    for (name, radius) in [("Small", 0.24), ("Tall", 0.3)] {
        let place = test.place(test.find(None, name));
        assert!((place.z - (-2.35 + radius)).abs() < 0.08, "{name}: {place}");
    }

    // A quarter turn comes from the animation, too.
    let forward = |test: &Test, name: &str| {
        let entity = test.scene.entity(test.find(None, name)).unwrap();
        Transform::world_rotation(test.scene.world(), entity) * Vec3::Z
    };
    let old = forward(&test, "Tall");
    test.run(0.05, &["Q"]);
    test.run(2.0, &[]);
    let new = forward(&test, "Tall");
    // To the left, seen from above.
    let expected = Quat::from_rotation_y(-90.0_f32.to_radians()) * old;
    assert!(new.distance(expected) < 0.1, "{old} {new}");

    // State machines in state machines.
    test.run(0.05, &["F"]);
    test.run(0.5, &[]);
    assert_eq!(test.state("Small"), "Base Layer.Fight.Guard");
    test.run(0.05, &["E"]);
    test.run(0.1, &[]);
    assert_eq!(test.state("Small"), "Base Layer.Fight.Combo.Jab");
    test.run(0.5, &[]);
    assert_eq!(test.state("Small"), "Base Layer.Fight.Combo.Hook");
    test.run(1.0, &[]);
    assert_eq!(test.state("Small"), "Base Layer.Fight.Guard");
    test.run(0.05, &["F"]);
    test.run(0.5, &[]);
    assert_eq!(test.state("Small"), "Base Layer.Move");

    // Hands, by a component and by a script.
    let pointer = test.find(None, "Pointer");
    let limb = test.scene.component::<TwoBoneIK>(pointer).unwrap().clone();
    let miss = test
        .place(limb.tip.get().unwrap())
        .distance(test.place(limb.target.get().unwrap()));
    assert!(miss < 0.02, "{miss}");
    let hand = test.bone("Reacher", "mixamorig:LeftHand");
    let target = test.place(test.find(None, "Target of the Reacher"));
    assert!(hand.distance(target) < 0.02, "{hand} {target}");
    let tentacle = test.find(None, "Tentacle");
    let chain = test.scene.component::<ChainIK>(tentacle).unwrap().clone();
    let tip = test.place(chain.tip.get().unwrap());
    assert!(tip.distance(test.place(chain.target.get().unwrap())) < 0.02);

    // One foot is on the step, and the other one on the ground.
    let feet = ["foot_l", "foot_r"].map(|foot| test.bone("On a Step", foot).y);
    assert!((feet[0] - feet[1]).abs() > 0.2, "{feet:?}");
    let feet = ["LeftFoot", "RightFoot"].map(|foot| {
        let place = test.bone("On a Slope", &format!("mixamorig:{foot}"));
        (place.x, place.y)
    });
    let slope = (feet[0].1 - feet[1].1) / (feet[0].0 - feet[1].0);
    assert!(
        (slope - 18.0_f32.to_radians().tan()).abs() < 0.05,
        "{feet:?}"
    );

    // OnAnimatorMove takes the place of the usual movement.
    let walker = test.find(None, "Slow Walker");
    test.game.scripting.save_values(&mut test.scene, walker);
    let scripts = test.scene.scripts(walker);
    let distance = scripts[0].values["distance"].as_f64().unwrap();
    assert!(distance > 3.0, "{distance}");

    test.game.stop(&mut test.scene);
    test.scene.restore(&before);
    let _ = fs::remove_dir_all(&root);
}
