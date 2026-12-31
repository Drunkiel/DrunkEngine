//! Runs real scripts with the .NET SDK. Skipped if it is not installed.

#![allow(clippy::unwrap_used, reason = "this is a test")]

use std::{
    fs,
    path::{Path, PathBuf},
    process, thread,
    time::{Duration, Instant},
};

use engine_animation::{Animators, name_hash};
use engine_audio::{Audio, SharedMixer};
use engine_input::{ActionAsset, ActionKind, ActionMap, InputFrame, KeySet, key_number};
use engine_physics::{
    Messages, Physics, Physics2D, Physics2DConfig, PhysicsConfig, register_functions,
};
use engine_project::sections::{InputSettings, TimeSettings};
use engine_scene::{
    ComponentRegistry, ObjectId, ObjectReference, Scene,
    animation::{ANIMATOR, Animator},
    assets::{Assets, ControllerReference, MeshReference, SpriteReference},
    bevy_ecs::component::Component,
    bevy_reflect::{Reflect, std_traits::ReflectDefault},
    components::{Time, Transform},
    engine_assets::{
        AssetLibrary, BuiltinSprite,
        animation::{
            AnimationClip, ClipEvent, ClipReference, Condition, ControllerData, Motion, Parameter,
            ParameterKind, Property, Transition, TransitionSource, TransitionTarget,
        },
        is_material, is_model, is_prefab,
    },
    glam::{Vec2, vec2, vec3},
    input::{PLAYER_INPUT, PlayerInput},
    mesh::PrimitiveMesh,
    object_reference,
    physics::{BoxCollider, HingeJoint, RIGIDBODY},
    physics_2d::{BoxCollider2D, COLLIDERS_2D},
    render::game_camera,
    templates::{ObjectTemplate, UiTemplate, default_scene},
    ui::{
        Button, Dropdown, EventArgument, EventCall, InputField, RectTransform,
        events::{self, EditKey, PointerButton, TextEvent, UiInput, UiState},
    },
};
use engine_scripting::{
    Application, FieldKind, Frame, MethodParameter, ScriptStatus, Scripting, read_input_actions,
    script_template,
};
use serde_json::{Value, json};

#[derive(Component, Reflect, Default)]
#[reflect(Default)]
struct Door {
    label: String,
    angle: f32,
}

impl Door {
    fn turn_by(&mut self, degrees: f32, times: i32) -> f32 {
        self.angle += degrees * times as f32;
        self.angle
    }

    fn describe(&self, end: String) -> String {
        format!("{} at {}{end}", self.label, self.angle)
    }

    fn close(&mut self) {
        self.angle = 0.0;
    }
}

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

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("engine_scripting_{}", process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Assets/Scripts")).unwrap();
        Self(root)
    }

    fn write(&self, name: &str, content: &str) {
        fs::write(self.0.join("Assets/Scripts").join(name), content).unwrap();
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn wait_for_compiler(scripting: &mut Scripting) -> ScriptStatus {
    let start = Instant::now();
    scripting.compile_changes();
    while scripting.status() == ScriptStatus::Compiling {
        assert!(start.elapsed() < Duration::from_secs(120));
        thread::sleep(Duration::from_millis(20));
        scripting.poll(Instant::now());
    }
    scripting.status()
}

const SCREEN: Vec2 = vec2(640.0, 480.0);

struct Game {
    scripting: Scripting,
    scene: Scene,
    time: f64,
    ui: UiInput,
}

impl Game {
    fn frame(&mut self) {
        self.time += 0.1;
        let frame = Frame {
            time: self.time,
            delta: 0.1,
            unscaled_delta: 0.1,
            fixed_delta: TimeSettings::default().fixed_timestep,
        };
        let axes = InputSettings::default().axes;
        let (scripting, scene) = (&mut self.scripting, &mut self.scene);
        scripting.input.update(0.1);
        self.ui.time = self.time;
        self.ui.delta = 0.1;
        let camera = game_camera(scene, SCREEN).map(|(_, from)| from);
        let messages = events::update(scene, &self.ui, camera, SCREEN);
        self.ui.buttons = Default::default();
        self.ui.text.clear();
        scripting.begin_frame(scene, &frame, &axes, &messages);
        for _ in 0..5 {
            scripting.fixed_update(scene);
            let mut messages = Physics::step(scene.world_mut(), true);
            messages.append(&mut Physics2D::step(scene.world_mut(), true));
            scripting.send_collisions(scene, &messages);
        }
        scripting.update(scene);
        let output = Animators::update(scene.world_mut(), 0.1, 0.1);
        scripting.send_animations(scene, &output);
        scripting.late_update(scene);
        Audio::update(scene);
    }

    fn start(&mut self) {
        self.time = 0.0;
        let config = PhysicsConfig::default();
        let delta = TimeSettings::default().fixed_timestep as f32;
        let listeners = self.scripting.listeners();
        Audio::start(
            self.scene.world_mut(),
            SharedMixer::default(),
            1.0,
            Default::default(),
        );
        Physics::start(self.scene.world_mut(), config, delta, listeners.clone());
        let config = Physics2DConfig::default();
        Physics2D::start(self.scene.world_mut(), config, delta, listeners);
        UiState::start(self.scene.world_mut());
        Animators::start(&mut self.scene, self.scripting.defaults());
        let assets = self.scene.world().resource::<Assets>();
        self.scripting.input.start(read_input_actions(assets));
        self.scripting.start(1.0);
    }

    /// One frame with these keys held.
    fn hold(&mut self, keys: &[&str]) {
        let mut held = KeySet::default();
        for key in keys {
            held.insert(key_number(key).unwrap());
        }
        self.scripting.input.add(InputFrame {
            held,
            ..Default::default()
        });
        self.frame();
    }

    /// Returns what the script has logged since the last call.
    fn take_log(&mut self, id: ObjectId) -> String {
        let log = self.value(id, "InputProbe", "log");
        let (scripting, scene) = (&mut self.scripting, &mut self.scene);
        scripting.set_value(scene, id, "InputProbe", "log", Some(json!("")));
        log.as_str().unwrap().to_owned()
    }

    fn step(&mut self, id: ObjectId, step: i32) {
        let (scripting, scene) = (&mut self.scripting, &mut self.scene);
        scripting.set_value(scene, id, "InputProbe", "step", Some(json!(step)));
        self.frame();
    }

    fn value(&mut self, id: ObjectId, class: &str, field: &str) -> Value {
        self.scripting.save_values(&mut self.scene, id);
        let scripts = self.scene.scripts(id);
        let script = scripts.iter().find(|script| script.class == class).unwrap();
        script.values[field].clone()
    }
}

/// One test, because there is only one .NET per process.
#[test]
fn scripts_run_and_can_be_changed() {
    log::set_logger(&Logger).unwrap();
    log::set_max_level(log::LevelFilter::Info);
    let project = Project::new();
    let mut registry = ComponentRegistry::with_engine_components();
    register_functions(&mut registry);
    engine_animation::register_functions(&mut registry);
    engine_audio::register_functions(&mut registry);
    registry
        .register::<Door>("tests.door", "Door")
        .unwrap()
        .function("turn_by", ["degrees", "times"], Door::turn_by)
        .function("describe", ["end"], Door::describe)
        .function("close", [], Door::close);
    let mut scene = Scene::new(registry.into());
    scene.world_mut().insert_resource(Time::default());
    default_scene(&mut scene);
    let probe = scene.create("Probe", None);
    let target = scene.create("Target", None);

    let mut scripting = Scripting::default();
    scripting.open_project(&project.0, scene.registry());
    assert_eq!(scripting.status(), ScriptStatus::Empty);

    // Errors are reported and do not break anything.
    project.write("Main.cs", "public class Broken { int }");
    if wait_for_compiler(&mut scripting) == ScriptStatus::Failed && dotnet_is_missing(&project.0) {
        eprintln!("skipped: the .NET SDK is not installed");
        return;
    }
    assert_eq!(scripting.status(), ScriptStatus::Failed);

    project.write("Main.cs", include_str!("scripts/Main.cs"));
    project.write("Helper.cs", include_str!("scripts/Helper.cs"));
    project.write("PhysicsProbe.cs", include_str!("scripts/PhysicsProbe.cs"));
    project.write(
        "Physics2DProbe.cs",
        include_str!("scripts/Physics2DProbe.cs"),
    );
    project.write("UiProbe.cs", include_str!("scripts/UiProbe.cs"));
    project.write("InputProbe.cs", include_str!("scripts/InputProbe.cs"));
    project.write("FieldProbe.cs", include_str!("scripts/FieldProbe.cs"));
    project.write("ModelProbe.cs", include_str!("scripts/ModelProbe.cs"));
    project.write(
        "AnimationProbe.cs",
        include_str!("scripts/AnimationProbe.cs"),
    );
    project.write("AudioProbe.cs", include_str!("scripts/AudioProbe.cs"));
    let sound = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test_projects/audio/sounds/Assets/Sounds/Coin.wav");
    let coin = project.0.join("Assets/Coin.wav");
    fs::copy(sound, &coin).unwrap();
    project.write("2 New-Script.cs", &script_template("2 New-Script"));
    fs::write(
        project.0.join("Assets/Controls.inputactions"),
        input_actions(),
    )
    .unwrap();
    let assets = Assets::new(AssetLibrary::open(project.0.join("Assets")));
    scripting.set_input_actions(read_input_actions(&assets));
    let coin = assets.audio_at(&coin).unwrap().id;
    // Not the settings of a real game.
    scripting.set_application(&Application {
        company: "Engine Tests".to_owned(),
        product: format!("Scripting {}", process::id()),
        version: "1.2".to_owned(),
        is_editor: false,
    });
    assert_eq!(wait_for_compiler(&mut scripting), ScriptStatus::Ready);

    let names: Vec<_> = scripting.classes().iter().map(|c| &c.name).collect();
    assert_eq!(
        names,
        [
            "AnimationProbe",
            "AudioProbe",
            "Bell",
            "FieldProbe",
            "InputProbe",
            "ModelProbe",
            "Physics2DProbe",
            "PhysicsProbe",
            "Probe",
            "Tests.Helper",
            "UiProbe",
            "_2NewScript"
        ]
    );
    let class = scripting.class("Probe").unwrap();
    let fields: Vec<_> = class.fields.iter().map(|f| f.name.as_str()).collect();
    let expected = [
        "speed", "mode", "target", "helper", "offset", "label", "results",
    ];
    assert_eq!(fields, expected);
    assert_eq!(class.fields[0].range, Some([0.0, 10.0]));
    assert_eq!(class.fields[0].header.as_deref(), Some("Movement"));
    assert_eq!(class.fields[1].kind, FieldKind::Enum);
    assert_eq!(class.fields[1].default, json!("Fast"));
    assert_eq!(class.fields[4].default, json!([1, 2, 3]));
    let requires = &scripting.class("Tests.Helper").unwrap().requires;
    assert_eq!(requires, &["engine.mesh_renderer"]);

    scene.add_script(probe, "Probe");
    scene.add_script(probe, "Missing");
    scene.add_script(target, "Tests.Helper");
    let helper_field = &class.fields[3];
    assert!(helper_field.accepts(&scene, target) && !helper_field.accepts(&scene, probe));
    for (field, value) in [
        ("speed", json!(7.5)),
        ("label", json!("saved")),
        ("mode", json!("Slow")),
        ("target", object_reference(target)),
        ("helper", object_reference(target)),
        // Left over from a field that had another type.
        ("offset", json!("wrong")),
    ] {
        scripting.set_value(&mut scene, probe, "Probe", field, Some(value));
    }
    let number = Some(json!(42));
    scripting.set_value(&mut scene, target, "Tests.Helper", "number", number);

    let physics_probe = add_physics_probe(&mut scene, &mut scripting);

    let physics_2d_probe = add_physics_2d_probe(&mut scene, &mut scripting);

    let ui_probe = add_ui_probe(&mut scene, &mut scripting, &project);

    let input_probe = add_input_probe(&mut scene, &mut scripting);
    let field_probe = add_field_probe(&mut scene, &mut scripting);

    let model_probe = add_model_probe(&mut scene, &mut scripting);

    let animation_probe = add_animation_probe(&mut scene, &mut scripting, &project);

    let audio_probe = scene.create("Audio Probe", None);
    scene.add_script(audio_probe, "AudioProbe");
    let coin = Some(json!({ "asset": coin, "part": 0 }));
    scripting.set_value(&mut scene, audio_probe, "AudioProbe", "clip", coin);

    let before = scene.snapshot();
    let mut game = Game {
        scripting,
        scene,
        time: 0.0,
        ui: UiInput::default(),
    };
    // Twice, because static fields have to start again.
    for _ in 0..2 {
        game.start();
        assert!(game.scripting.is_running());
        for _ in 0..12 {
            game.frame();
        }
        let mut held = KeySet::default();
        for key in ["Space", "D", "Mouse0"] {
            held.insert(key_number(key).unwrap());
        }
        game.scripting.input.add(InputFrame {
            held,
            pressed: held,
            mouse: [30.0, 40.0],
            screen: [640.0, 480.0],
            ..Default::default()
        });
        game.frame();
        game.frame();
        assert_eq!(game.value(probe, "Probe", "results"), json!("done"));
        assert_eq!(game.value(probe, "Probe", "speed"), json!(7.5));

        for _ in 0..18 {
            game.frame();
        }
        let results = game.value(physics_probe, "PhysicsProbe", "results");
        assert_eq!(results, json!("enter;trigger Ball;jump;exit;enter;"));
        let results = game.value(physics_2d_probe, "Physics2DProbe", "results");
        assert_eq!(results, json!("enter;trigger Coin;jump;exit;enter;"));
        assert_eq!(game.value(ui_probe, "UiProbe", "results"), json!("done"));
        assert_eq!(game.value(model_probe, "ModelProbe", "results"), json!(""));
        assert!(!game.value(model_probe, "ModelProbe", "shown").is_null());
        let results = game.value(animation_probe, "AnimationProbe", "results");
        assert_eq!(results, json!("step 3;high;Finished!;"));
        let results = game.value(audio_probe, "AudioProbe", "results");
        assert_eq!(results, json!("done"));
        let info = game.scene.entity(animation_probe).unwrap();
        let info = Animators::state_info(game.scene.world_mut(), info, 0, false).unwrap();
        assert_eq!(info.name_hash, name_hash("Idle"));
        let stays = game.value(physics_probe, "PhysicsProbe", "stays");
        assert!((30..100).contains(&stays.as_i64().unwrap()), "{stays}");

        // The Inspector changes the running game.
        let Game {
            scripting, scene, ..
        } = &mut game;
        scripting.set_value(scene, probe, "Probe", "speed", Some(json!(3.0)));
        scripting.set_enabled(scene, target, "Tests.Helper", false);
        assert_eq!(game.value(probe, "Probe", "speed"), json!(3));
        let log = game.value(target, "Tests.Helper", "log");
        assert_eq!(log, json!("enable,disable,"));

        // The editor removes and adds objects and scripts.
        game.scene.remove(target);
        let added = game.scene.create("Added", None);
        game.scene.add_script(added, "Tests.Helper");
        game.scene.remove_script(probe, "Probe");
        game.frame();
        let log = game.value(added, "Tests.Helper", "log");
        assert_eq!(log, json!("enable,"));

        game.scripting.stop(&mut game.scene);
        assert!(!game.scripting.is_running());
        game.scene.restore(&before);
    }
    game.start();
    game.frame();
    test_input(&mut game, input_probe);
    test_fields(&mut game, field_probe);
    game.scripting.stop(&mut game.scene);
    game.scene.restore(&before);

    // Changes made while the game runs are compiled after it stops.
    let Game {
        mut scripting,
        mut scene,
        ..
    } = game;
    scripting.start(1.0);
    project.write("Helper.cs", &script_template("Helper"));
    project.write(
        "Main.cs",
        "public class Mover : Engine.MonoBehaviour { public float speed = 3; \
         void Update() { transform.position += Engine.Vector3.up * speed * Engine.Time.deltaTime; } }",
    );
    scripting.poll(Instant::now() + Duration::from_secs(5));
    assert_eq!(scripting.status(), ScriptStatus::Ready);
    scripting.stop(&mut scene);
    assert_eq!(wait_for_compiler(&mut scripting), ScriptStatus::Ready);
    assert!(scripting.class("Mover").is_some() && scripting.class("Probe").is_none());

    scene.add_script(target, "Mover");
    let mut game = Game {
        scripting,
        scene,
        time: 0.0,
        ui: UiInput::default(),
    };
    game.start();
    let started = Instant::now();
    for _ in 0..100 {
        game.frame();
    }
    println!("one frame takes {:?}", started.elapsed() / 100);
    let position = game.scene.component::<Transform>(target).unwrap().position;
    assert!((position.y - 30.0).abs() < 1e-3, "{position}");
    game.scripting.stop(&mut game.scene);
}

/// Two meters above the ground, with a trigger that a ball falls through.
fn add_physics_probe(scene: &mut Scene, scripting: &mut Scripting) -> ObjectId {
    let mut create = |mesh, position, layer| {
        let id = ObjectTemplate::Mesh(mesh).create(scene, None);
        scene.edit_component(id, |t: &mut Transform| t.position = position);
        scene.set_layer(id, layer);
        id
    };
    let ground = create(PrimitiveMesh::Plane, vec3(200.0, 0.0, 0.0), 3);
    let probe = create(PrimitiveMesh::Cube, vec3(200.0, 2.0, 0.0), 0);
    let ball = create(PrimitiveMesh::Sphere, vec3(202.0, 9.0, 0.0), 6);
    scene.set_name(ball, "Ball");
    scene.add_component(ball, RIGIDBODY);
    scene.add_component(probe, RIGIDBODY);
    let zone = scene.create("Zone", Some(probe));
    scene.edit_component(zone, |t: &mut Transform| t.position.y = 2.0);
    scene.add_component(zone, "engine.box_collider");
    scene.edit_component(zone, |collider: &mut BoxCollider| {
        collider.is_trigger = true;
        collider.size.x = 6.0;
    });
    let door = scene.create("Door", None);
    scene.edit_component(door, |t: &mut Transform| t.position.x = 100.0);
    scene.add_component(door, "engine.hinge_joint");
    scene.edit_component(door, |joint: &mut HingeJoint| {
        joint.connected_body = ObjectReference::new(Some(probe));
    });

    let class = scripting.class("PhysicsProbe").unwrap().clone();
    assert_eq!(class.messages(), Messages::from_bits(0b1111));
    assert_eq!(class.fields[3].kind, FieldKind::LayerMask);
    assert!(class.fields[1].accepts(scene, ground) && !class.fields[1].accepts(scene, door));
    assert!(class.fields[2].accepts(scene, door) && !class.fields[2].accepts(scene, ground));
    scripting.set_layers(&["Default", "UI", "", "Ground"].map(str::to_owned));
    scene.add_script(probe, "PhysicsProbe");
    for (field, value) in [
        ("body", object_reference(probe)),
        ("ground", object_reference(ground)),
        ("joint", object_reference(door)),
        ("mask", json!(1 << 3)),
    ] {
        scripting.set_value(scene, probe, "PhysicsProbe", field, Some(value));
    }
    probe
}

/// A sprite two meters above the ground, with a child that is a trigger.
fn add_physics_2d_probe(scene: &mut Scene, scripting: &mut Scripting) -> ObjectId {
    let mut create = |template: ObjectTemplate, position| {
        let id = template.create(scene, None);
        scene.edit_component(id, |t: &mut Transform| t.position = position);
        id
    };
    let ground = create(ObjectTemplate::StaticSprite, vec3(300.0, -0.5, 0.0));
    let probe = create(ObjectTemplate::DynamicSprite, vec3(300.0, 2.0, 4.0));
    let coin = create(ObjectTemplate::DynamicSprite, vec3(303.0, 9.0, 0.0));
    scene.edit_component(ground, |t: &mut Transform| t.scale.x = 20.0);
    scene.set_layer(ground, 3);
    scene.set_layer(coin, 6);
    scene.set_name(coin, "Coin");
    let zone = scene.create("Zone", Some(probe));
    scene.edit_component(zone, |t: &mut Transform| t.position.y = 2.0);
    scene.add_component(zone, COLLIDERS_2D[0]);
    scene.edit_component(zone, |collider: &mut BoxCollider2D| {
        collider.is_trigger = true;
        collider.size.x = 8.0;
    });

    let class = scripting.class("Physics2DProbe").unwrap().clone();
    // Nothing for the method with the wrong parameter.
    assert_eq!(class.messages(), Messages::from_bits(0b1101 << 6));
    let accepts = |field: usize, id| class.fields[field].accepts(scene, id);
    assert!(accepts(0, probe) && !accepts(0, ground));
    assert!(accepts(1, ground));
    scene.add_script(probe, "Physics2DProbe");
    for (field, value) in [
        ("body", object_reference(probe)),
        ("ground", object_reference(ground)),
        ("mask", json!(1 << 3)),
    ] {
        scripting.set_value(scene, probe, "Physics2DProbe", field, Some(value));
    }
    probe
}

fn add_ui_probe(scene: &mut Scene, scripting: &mut Scripting, project: &Project) -> ObjectId {
    let folder = project.0.join("Assets");
    fs::create_dir_all(folder.join("Enemies")).unwrap();
    let slime = image::RgbaImage::new(8, 8);
    slime.save(folder.join("Enemies/Slime.png")).unwrap();
    fs::create_dir_all(folder.join("Models")).unwrap();
    let roof = "v 0 0 0\nv 0 0 1\nv 1 1 0\nv 1 1 1\nv 2 0 0\nv 2 0 1\n\
                usemtl Wood\nf 1 2 4 3\nusemtl Tiles\nf 3 4 6 5\n";
    fs::write(folder.join("Models/Roof.obj"), roof).unwrap();
    let gold = r#"{"color": [1, 0.5, 0, 1], "metallic": 1, "smoothness": 0.75}"#;
    fs::write(folder.join("Models/Gold.mat"), gold).unwrap();
    let lamp = json!({ "format_version": 5, "objects": [
        { "id": 1, "name": "Lamp", "scripts": [{ "class": "Bell" }] },
        { "id": 2, "name": "Bulb", "parent": 1,
            "components": { "engine.point_light": { "range": 7.0 } } },
    ]});
    fs::write(folder.join("Models/Lamp.prefab"), lamp.to_string()).unwrap();
    let assets = Assets::new(AssetLibrary::open(folder));
    scene.world_mut().insert_resource(assets);

    let image = ObjectTemplate::Ui(UiTemplate::Image).create(scene, None);
    let class = scripting.class("UiProbe").unwrap();
    let kinds: Vec<_> = class.fields.iter().map(|field| field.kind).collect();
    assert_eq!(
        kinds[..3],
        [FieldKind::Sprite, FieldKind::Font, FieldKind::Color]
    );
    assert_eq!(class.fields[2].default["a"], json!(0.25));
    let probe = scene.create("UI", None);
    scene.add_script(probe, "UiProbe");
    let circle = SpriteReference::from(BuiltinSprite::Circle);
    for (field, value) in [
        (
            "icon",
            json!({ "texture": circle.texture, "sprite": circle.sprite }),
        ),
        ("tint", json!({ "r": 0, "g": 0, "b": 1, "a": 0.5 })),
        ("image", object_reference(image)),
    ] {
        scripting.set_value(scene, probe, "UiProbe", field, Some(value));
    }
    probe
}

fn add_animation_probe(
    scene: &mut Scene,
    scripting: &mut Scripting,
    project: &Project,
) -> ObjectId {
    fs::create_dir_all(project.0.join("Assets/Animations")).unwrap();
    let mut clip = AnimationClip::default();
    let height = Property::new("", "script:AnimationProbe", "height");
    clip.curve_mut(&height).set(0.0, 0.0);
    clip.curve_mut(&height).set(1.0, 10.0);
    clip.events = vec![
        ClipEvent {
            time: 0.0,
            function: "Step".to_owned(),
            integer: 3,
            ..Default::default()
        },
        ClipEvent {
            time: 0.95,
            function: "Finished".to_owned(),
            text: "!".to_owned(),
            ..Default::default()
        },
    ];
    let mut assets = scene.world_mut().resource_mut::<Assets>();
    let path = |name: &str| project.0.join("Assets/Animations").join(name);
    let clip = assets.write_asset(&path("Wave.anim"), &clip).unwrap();
    let mut data = ControllerData::default();
    for (name, kind) in [
        ("Wave", ParameterKind::Trigger),
        ("Speed", ParameterKind::Float),
    ] {
        data.parameters.push(Parameter {
            name: name.to_owned(),
            kind,
            default: 0.0,
        });
    }
    let layer = &mut data.layers[0];
    let idle = layer.add_state("Idle", Motion::None, [0.0; 2]);
    let clip = ClipReference {
        asset: clip,
        clip: 0,
    };
    let wave = layer.add_state("Wave", Motion::Clip(clip), [0.0; 2]);
    layer.transitions.push(Transition {
        from: TransitionSource::State(idle),
        to: TransitionTarget::State(wave),
        conditions: vec![Condition {
            parameter: "Wave".to_owned(),
            ..Default::default()
        }],
        has_exit_time: false,
        duration: 0.0,
        ..Default::default()
    });
    let controller = assets.write_asset(&path("Hero.controller"), &data).unwrap();

    let probe = scene.create("Animated", None);
    scene.add_component(probe, ANIMATOR);
    scene.edit_component(probe, |animator: &mut Animator| {
        animator.controller = ControllerReference(controller);
    });
    scene.add_script(probe, "AnimationProbe");
    let value = json!({ "asset": controller, "part": 0 });
    scripting.set_value(scene, probe, "AnimationProbe", "controller", Some(value));
    probe
}

fn add_model_probe(scene: &mut Scene, scripting: &mut Scripting) -> ObjectId {
    let class = scripting.class("ModelProbe").unwrap();
    let kinds: Vec<_> = class.fields.iter().map(|field| field.kind).collect();
    assert_eq!(
        kinds[..4],
        [
            FieldKind::Material,
            FieldKind::Mesh,
            FieldKind::Model,
            FieldKind::Texture
        ]
    );
    let assets = scene.world().resource::<Assets>();
    let gold = assets.find("Models/Gold", is_material).unwrap();
    let roof = assets.find("Models/Roof", is_model).unwrap();
    let lamp = assets.find("Models/Lamp", is_prefab).unwrap();
    let probe = scene.create("Models", None);
    scene.add_script(probe, "ModelProbe");
    let sphere = MeshReference::from(PrimitiveMesh::Sphere);
    for (field, value) in [
        ("gold", json!({ "asset": gold, "part": 0 })),
        (
            "mesh",
            json!({ "asset": sphere.asset, "part": sphere.mesh }),
        ),
        ("model", json!({ "asset": roof, "part": 0 })),
        ("lamp", json!({ "asset": lamp, "part": 0 })),
    ] {
        scripting.set_value(scene, probe, "ModelProbe", field, Some(value));
    }
    probe
}

/// The template with some more actions.
fn input_actions() -> String {
    let mut asset = ActionAsset::template("Controls");
    let player = &mut asset.maps[0];
    player.add_action("Charge", ActionKind::Button, "Button");
    player.actions.last_mut().unwrap().interactions = "Hold(duration=0.25)".to_owned();
    player.add_binding("Charge", "<Keyboard>/c", "Keyboard&Mouse");
    let mut car = ActionMap::new("Car");
    car.add_action("Drive", ActionKind::Button, "Button");
    car.add_binding("Drive", "<Keyboard>/w", "Keyboard&Mouse");
    asset.maps.push(car);
    asset.to_text()
}

/// An object with a script that is also an element of a canvas, above a button and a slider.
fn add_input_probe(scene: &mut Scene, scripting: &mut Scripting) -> ObjectId {
    let class = scripting.class("InputProbe").unwrap();
    let kinds: Vec<_> = class.fields.iter().map(|field| field.kind).collect();
    assert_eq!(
        kinds[..2],
        [FieldKind::InputAction, FieldKind::InputActions]
    );
    let methods: Vec<_> = class
        .methods
        .iter()
        .map(|m| (m.name.as_str(), m.parameter))
        .collect();
    assert!(methods.contains(&("Play", MethodParameter::None)));
    assert!(methods.contains(&("Volume", MethodParameter::Number)));
    assert!(
        !methods
            .iter()
            .any(|(name, _)| *name == "NotOffered" || *name == "OnMove")
    );

    let assets = scene.world().resource::<Assets>();
    let asset = read_input_actions(assets).remove(0);
    let jump = asset.2.maps[0].action("Jump").unwrap().id.clone();

    let create = |scene: &mut Scene, template, parent, x| {
        let id = ObjectTemplate::Ui(template).create(scene, parent);
        scene.edit_component(id, |rect: &mut RectTransform| rect.anchored_position.x = x);
        id
    };
    let probe = create(scene, UiTemplate::Image, None, 200.0);
    scene.set_name(probe, "Input");
    let button = create(scene, UiTemplate::Button, Some(probe), -400.0);
    let slider = create(scene, UiTemplate::Slider, Some(probe), -200.0);
    scene.add_component(probe, PLAYER_INPUT);
    scene.edit_component(probe, |player: &mut PlayerInput| player.actions.0 = asset.0);
    let call = |method: &str, argument| EventCall {
        target: ObjectReference::new(Some(probe)),
        class: "InputProbe".to_owned(),
        method: method.to_owned(),
        argument,
    };
    scene.edit_component(button, |button: &mut Button| {
        button.on_click.0 = vec![
            call("Play", EventArgument::None),
            call("Volume", EventArgument::Number(0.5)),
            call("Mode", EventArgument::Text("hard".to_owned())),
            EventCall {
                target: ObjectReference::new(Some(slider)),
                class: EventCall::GAME_OBJECT.to_owned(),
                method: "SetActive".to_owned(),
                argument: EventArgument::Bool(false),
            },
        ];
    });
    scene.add_script(probe, "InputProbe");
    for (field, value) in [
        ("jump", json!({ "input_actions": asset.0, "action": jump })),
        ("asset", json!({ "input_actions": asset.0 })),
        ("button", object_reference(button)),
        ("slider", object_reference(slider)),
    ] {
        scripting.set_value(scene, probe, "InputProbe", field, Some(value));
    }
    probe
}

fn add_field_probe(scene: &mut Scene, scripting: &mut Scripting) -> ObjectId {
    let create = |scene: &mut Scene, template, y| {
        let id = ObjectTemplate::Ui(template).create(scene, None);
        scene.edit_component(id, |rect: &mut RectTransform| {
            rect.anchored_position = vec2(-220.0, y);
        });
        id
    };
    let field = create(scene, UiTemplate::InputField, 200.0);
    let dropdown = create(scene, UiTemplate::Dropdown, 160.0);
    let view = create(scene, UiTemplate::ScrollView, -120.0);
    let probe = scene.create("Fields", None);
    let call = |method: &str| EventCall {
        target: ObjectReference::new(Some(probe)),
        class: "FieldProbe".to_owned(),
        method: method.to_owned(),
        argument: EventArgument::Value,
    };
    scene.edit_component(field, |field: &mut InputField| {
        field.on_end_edit.0 = vec![call("Written")];
    });
    scene.edit_component(dropdown, |dropdown: &mut Dropdown| {
        dropdown.on_value_changed.0 = vec![call("Chosen")];
    });
    scene.add_script(probe, "FieldProbe");
    for (name, id) in [("field", field), ("dropdown", dropdown), ("view", view)] {
        let value = object_reference(id);
        scripting.set_value(scene, probe, "FieldProbe", name, Some(value));
    }
    probe
}

fn test_fields(game: &mut Game, probe: ObjectId) {
    let take_log = |game: &mut Game| {
        let log = game.value(probe, "FieldProbe", "log");
        let (scripting, scene) = (&mut game.scripting, &mut game.scene);
        scripting.set_value(scene, probe, "FieldProbe", "log", Some(json!("")));
        log
    };
    let step = |game: &mut Game, step: i32| {
        let (scripting, scene) = (&mut game.scripting, &mut game.scene);
        scripting.set_value(scene, probe, "FieldProbe", "step", Some(json!(step)));
        game.frame();
        game.frame();
    };
    assert_eq!(game.value(probe, "FieldProbe", "results"), json!(""));
    game.ui.pointer = None;
    step(game, 1);
    step(game, 2);
    let key = |key| TextEvent::Key {
        key,
        shift: false,
        word: false,
    };
    game.ui.text = vec![TextEvent::SelectAll, TextEvent::Insert("Ann".to_owned())];
    game.frame();
    assert_eq!(take_log(game), json!("text Ann,"));
    game.ui.text = vec![key(EditKey::Enter)];
    game.frame();
    assert_eq!(take_log(game), json!("written Ann,end,submit,"));
    step(game, 3);
    step(game, 4);

    let click = |game: &mut Game, y: f32| {
        game.ui.pointer = Some(SCREEN / 2.0 + vec2(-220.0, y));
        for (pressed, released) in [(true, false), (false, true)] {
            game.ui.buttons[0] = PointerButton { pressed, released };
            game.frame();
        }
    };
    click(game, 160.0);
    // The second option.
    click(game, 160.0 - 15.0 - 2.0 - 4.0 - 24.0 - 12.0);
    assert_eq!(take_log(game), json!("chosen 1,option 1 Hard,"));
    assert_eq!(game.value(probe, "FieldProbe", "results"), json!(""));
}

fn test_input(game: &mut Game, probe: ObjectId) {
    assert_eq!(game.value(probe, "InputProbe", "results"), json!(""));
    assert_eq!(game.take_log(probe), "");
    game.hold(&["Space"]);
    assert_eq!(game.take_log(probe), "started,jump 1,message,");
    game.hold(&["W"]);
    assert_eq!(game.take_log(probe), "move (0.00, 1.00),canceled,");
    game.hold(&["C"]);
    game.hold(&["C"]);
    game.hold(&["C"]);
    assert_eq!(game.take_log(probe), "move (0.00, 0.00),");
    game.hold(&["C"]);
    assert_eq!(game.take_log(probe), "charged,");
    game.hold(&[]);

    // The pointer, from the button to the image of the script itself.
    let point = |game: &mut Game, x: f32| {
        game.ui.pointer = Some(SCREEN / 2.0 + vec2(x, 0.0));
        game.frame();
    };
    let click = |game: &mut Game| {
        for (pressed, released) in [(true, false), (false, true)] {
            game.ui.buttons[0] = PointerButton { pressed, released };
            game.frame();
        }
    };
    point(game, 0.0);
    assert_eq!(game.take_log(probe), "enter,");
    click(game);
    // As in Unity, a slider does not handle clicks, so the script above it gets them.
    assert_eq!(game.take_log(probe), "slider 0.5,clicked Left 1,");
    point(game, -200.0);
    click(game);
    // The button hides the click from the script above it, and the slider afterwards.
    let expected = "play,volume 0.5,mode hard,click,";
    assert_eq!(game.take_log(probe), expected);
    point(game, 200.0);
    click(game);
    click(game);
    // 0.2 seconds from one to the next, so the second one makes it a double click.
    assert_eq!(game.take_log(probe), "clicked Left 1,clicked Left 2,");
    game.ui.buttons[0].pressed = true;
    game.frame();
    point(game, 220.0);
    game.ui.buttons[0].released = true;
    game.frame();
    assert_eq!(game.take_log(probe), "drag Input,drop,");

    // Another key for an action.
    game.step(probe, 1);
    game.hold(&["K"]);
    assert_eq!(game.take_log(probe), "chosen,");
    game.hold(&[]);
    game.hold(&["Space"]);
    assert_eq!(game.take_log(probe), "");
    game.hold(&["K"]);
    assert_eq!(game.take_log(probe), "started,jump 1,message,");
    game.hold(&[]);
    game.step(probe, 2);
    game.step(probe, 3);
    game.take_log(probe);
    game.hold(&["W", "K"]);
    assert_eq!(game.take_log(probe), "drive,");
    game.step(probe, 4);
    assert_eq!(game.value(probe, "InputProbe", "results"), json!(""));
}

/// The engine writes the C# project only if it was built with the SDK.
fn dotnet_is_missing(root: &Path) -> bool {
    !root.join("Scripts.csproj").exists()
}
