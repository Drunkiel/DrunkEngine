//! Runs real scripts with the .NET SDK. Skipped if it is not installed.

#![allow(clippy::unwrap_used, reason = "this is a test")]

use std::{
    fs,
    path::{Path, PathBuf},
    process, thread,
    time::{Duration, Instant},
};

use engine_project::sections::{InputSettings, TimeSettings};
use engine_scene::{
    ComponentRegistry, ObjectId, Scene,
    bevy_ecs::component::Component,
    bevy_reflect::{Reflect, std_traits::ReflectDefault},
    components::{Time, Transform},
    object_reference,
    templates::default_scene,
};
use engine_scripting::{
    FieldKind, Frame, InputFrame, KeySet, ScriptStatus, Scripting, key_number, script_template,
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

struct Game {
    scripting: Scripting,
    scene: Scene,
    time: f64,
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
        self.scripting.update(&mut self.scene, &frame, 5, &axes);
        self.scripting.late_update(&mut self.scene);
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
    project.write("2 New-Script.cs", &script_template("2 New-Script"));
    assert_eq!(wait_for_compiler(&mut scripting), ScriptStatus::Ready);

    let names: Vec<_> = scripting.classes().iter().map(|c| &c.name).collect();
    assert_eq!(names, ["Probe", "Tests.Helper", "_2NewScript"]);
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

    let before = scene.snapshot();
    let mut game = Game {
        scripting,
        scene,
        time: 0.0,
    };
    // Twice, because static fields have to start again.
    for _ in 0..2 {
        game.time = 0.0;
        game.scripting.start(1.0);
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
    };
    game.scripting.start(1.0);
    let started = Instant::now();
    for _ in 0..100 {
        game.frame();
    }
    println!("one frame takes {:?}", started.elapsed() / 100);
    let position = game.scene.component::<Transform>(target).unwrap().position;
    assert!((position.y - 30.0).abs() < 1e-3, "{position}");
    game.scripting.stop(&mut game.scene);
}

/// The engine writes the C# project only if it was built with the SDK.
fn dotnet_is_missing(root: &Path) -> bool {
    !root.join("Scripts.csproj").exists()
}
