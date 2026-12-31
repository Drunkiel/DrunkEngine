use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use engine_scene::{
    ComponentRegistry, ObjectId, Scene,
    animation::{ANIMATOR, Animator},
    assets::{Assets, ControllerReference, SpriteReference},
    components::{Camera, Transform},
    engine_assets::{
        AssetLibrary,
        animation::{
            AnimationClip, BlendChild, BlendTree, ClipEvent, ClipReference, Condition,
            ConditionMode, ControllerData, Interruption, Layer, LayerBlending, Motion, OBJECT,
            Parameter, ParameterKind, Property, Transition, TransitionSource, TransitionTarget,
            TreeKind,
        },
    },
    glam::Vec3,
    sprites::SpriteRenderer,
};
use serde_json::json;

use crate::{AnimationOutput, Animators, ClipPreview, ScriptDefaults, StateChange, name_hash};

const TRANSFORM: &str = "engine.transform";

/// A scene with one object that has an Animator, and a child called `Arm`.
pub struct Game {
    pub scene: Scene,
    pub root: ObjectId,
    arm: ObjectId,
    pub folder: PathBuf,
    pub library: AssetLibrary,
}

impl Game {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("engine_animation_{}_{number}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        let mut registry = ComponentRegistry::with_engine_components();
        crate::register_functions(&mut registry);
        let mut scene = Scene::new(Arc::new(registry));
        let root = scene.create("Hero", None);
        let arm = scene.create("Arm", Some(root));
        scene.add_component(root, ANIMATOR);
        Self {
            scene,
            root,
            arm,
            library: AssetLibrary::open(folder.clone()),
            folder,
        }
    }

    /// A clip that takes one second, in which the position changes from one number to another.
    pub fn move_clip(
        &mut self,
        name: &str,
        path: &str,
        axis: &str,
        from: f32,
        to: f32,
    ) -> ClipReference {
        let mut clip = AnimationClip::default();
        let property = Property::new(path, TRANSFORM, &format!("position.{axis}"));
        let curve = clip.curve_mut(&property);
        curve.edit(|keys| {
            *keys = [(0.0, from), (1.0, to)]
                .map(
                    |(time, value)| engine_scene::engine_assets::animation::Keyframe {
                        time,
                        value,
                        tangents: engine_scene::engine_assets::animation::Tangents::Linear,
                        ..Default::default()
                    },
                )
                .to_vec();
        });
        self.clip(name, &clip)
    }

    fn clip(&mut self, name: &str, clip: &AnimationClip) -> ClipReference {
        let path = self.folder.join(format!("{name}.anim"));
        let asset = self.library.write_asset(&path, clip).unwrap();
        ClipReference { asset, clip: 0 }
    }

    pub fn start(&mut self, data: &ControllerData) {
        self.set_controller(data);
        Animators::start(&mut self.scene, ScriptDefaults::default());
    }

    fn set_controller(&mut self, data: &ControllerData) {
        let path = self.folder.join("Hero.controller");
        let id = self.library.write_asset(&path, data).unwrap();
        let assets = Assets::new(self.library.clone());
        self.scene.world_mut().insert_resource(assets);
        self.scene
            .edit_component(self.root, |animator: &mut Animator| {
                animator.controller = ControllerReference(id);
            });
    }

    pub fn update(&mut self, delta: f32) -> AnimationOutput {
        Animators::update(self.scene.world_mut(), delta, delta)
    }

    pub fn position(&self, id: ObjectId) -> Vec3 {
        self.scene.component::<Transform>(id).unwrap().position
    }

    fn set(&mut self, parameter: usize, value: f32) {
        let entity = self.scene.entity(self.root).unwrap();
        Animators::set_parameter(self.scene.world_mut(), entity, parameter, value);
    }

    fn state(&mut self, layer: i32) -> i32 {
        let entity = self.scene.entity(self.root).unwrap();
        Animators::state_info(self.scene.world_mut(), entity, layer, false)
            .unwrap()
            .name_hash
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn parameter(name: &str, kind: ParameterKind) -> Parameter {
    Parameter {
        name: name.to_owned(),
        kind,
        default: 0.0,
    }
}

fn condition(name: &str, mode: ConditionMode, threshold: f32) -> Condition {
    Condition {
        parameter: name.to_owned(),
        mode,
        threshold,
    }
}

fn is_close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn transitions_follow_parameters() {
    let mut game = Game::new();
    let idle = game.move_clip("Idle", "", "x", 0.0, 0.0);
    let run = game.move_clip("Run", "", "x", 10.0, 10.0);
    let jump = game.move_clip("Jump", "Arm", "y", 0.0, 4.0);
    let mut data = ControllerData::with_clip("Idle", idle);
    data.parameters = vec![
        parameter("Speed", ParameterKind::Float),
        parameter("Jump", ParameterKind::Trigger),
    ];
    let layer = &mut data.layers[0];
    let run = layer.add_state("Run", Motion::Clip(run), [0.0; 2]);
    let jump = layer.add_state("Jump", Motion::Clip(jump), [0.0; 2]);
    let faster = condition("Speed", ConditionMode::Greater, 0.5);
    let slower = condition("Speed", ConditionMode::Less, 0.5);
    for (from, to, conditions) in [(1, run, vec![faster]), (run, 1, vec![slower])] {
        layer.transitions.push(Transition {
            from: TransitionSource::State(from),
            to: TransitionTarget::State(to),
            conditions,
            has_exit_time: false,
            duration: 1.0,
            ..Default::default()
        });
    }
    layer.transitions.push(Transition {
        conditions: vec![condition("Jump", ConditionMode::If, 0.0)],
        to: TransitionTarget::State(jump),
        has_exit_time: false,
        duration: 0.0,
        ..Default::default()
    });
    layer.transitions.push(Transition {
        from: TransitionSource::State(jump),
        to: TransitionTarget::Exit,
        exit_time: 1.0,
        duration: 0.0,
        ..Default::default()
    });
    game.start(&data);

    game.update(0.1);
    assert_eq!(game.state(0), name_hash("Idle"));
    game.set(0, 1.0);
    game.update(0.1);
    // Half of the way from one state to the other.
    game.update(0.5);
    let x = game.position(game.root).x;
    assert!(is_close(x, 5.0), "{x}");
    game.update(0.5);
    assert_eq!(game.state(0), name_hash("Run"));
    assert_eq!(game.position(game.root).x, 10.0);

    game.set(1, 1.0);
    game.update(0.1);
    assert_eq!(game.state(0), name_hash("Jump"));
    game.update(0.5);
    let arm = game.arm;
    assert!(is_close(game.position(arm).y, 2.0));
    // Values that a state does not change are those from the start.
    assert_eq!(game.position(game.root).x, 0.0);
    // The trigger was used up, and the state ends by itself.
    game.update(0.5);
    assert_eq!(game.state(0), name_hash("Idle"));
    assert_eq!(game.position(arm).y, 0.0);
}

#[test]
fn transitions_can_be_interrupted() {
    let mut game = Game::new();
    let clips =
        [("A", 0.0), ("B", 8.0), ("C", 100.0)].map(|(name, x)| game.move_clip(name, "", "x", x, x));
    let mut data = ControllerData::with_clip("A", clips[0]);
    data.parameters = vec![
        parameter("B", ParameterKind::Bool),
        parameter("C", ParameterKind::Bool),
    ];
    let layer = &mut data.layers[0];
    // Earlier ones can take the place of later ones.
    for (name, clip) in [("C", clips[2]), ("B", clips[1])] {
        let id = layer.add_state(name, Motion::Clip(clip), [0.0; 2]);
        layer.transitions.push(Transition {
            from: TransitionSource::State(1),
            to: TransitionTarget::State(id),
            conditions: vec![condition(name, ConditionMode::If, 0.0)],
            has_exit_time: false,
            duration: 1.0,
            interruption: Interruption::Current,
            ..Default::default()
        });
    }
    game.start(&data);
    game.set(0, 1.0);
    game.update(0.0);
    game.update(0.5);
    assert!(is_close(game.position(game.root).x, 4.0));
    game.set(1, 1.0);
    game.update(0.0);
    // From where it was, without a jump.
    assert!(is_close(game.position(game.root).x, 4.0));
    game.update(0.5);
    assert!(is_close(game.position(game.root).x, 52.0));
    game.update(0.6);
    assert_eq!(game.state(0), name_hash("C"));
}

#[test]
fn blend_trees_and_layers() {
    let mut game = Game::new();
    let walk = game.move_clip("Walk", "", "x", 0.0, 2.0);
    let run = game.move_clip("Run", "", "x", 0.0, 6.0);
    let wave = game.move_clip("Wave", "Arm", "x", 5.0, 5.0);
    let breathe = game.move_clip("Breathe", "", "x", 100.0, 101.0);
    let children = [(walk, 0.0), (run, 1.0)].map(|(clip, x)| BlendChild {
        clip,
        position: [x, 0.0],
        ..Default::default()
    });
    let mut data = ControllerData::default();
    data.parameters
        .push(parameter("Speed", ParameterKind::Float));
    let tree = BlendTree {
        kind: TreeKind::OneD,
        x: "Speed".to_owned(),
        children: children.to_vec(),
        ..Default::default()
    };
    data.layers[0].add_state("Move", Motion::BlendTree(tree), [0.0; 2]);
    let mut arms = Layer {
        name: "Arms".to_owned(),
        weight: 0.5,
        mask: vec!["Arm".to_owned()],
        ..Default::default()
    };
    arms.add_state("Wave", Motion::Clip(wave), [0.0; 2]);
    let mut additive = Layer {
        name: "Breathing".to_owned(),
        blending: LayerBlending::Additive,
        ..Default::default()
    };
    additive.add_state("Breathe", Motion::Clip(breathe), [0.0; 2]);
    data.layers.extend([arms, additive]);
    game.start(&data);
    game.set(0, 0.5);
    game.update(0.5);
    // 0.5 from walking, 1.5 from running, and 0.5 more than at the start of breathing.
    assert!(is_close(game.position(game.root).x, 2.5));
    let arm = game.arm;
    assert!(is_close(game.position(arm).x, 2.5));

    let entity = game.scene.entity(game.root).unwrap();
    let info = Animators::state_info(game.scene.world_mut(), entity, 1, false).unwrap();
    assert_eq!(info.full_path_hash, name_hash("Arms.Wave"));
    assert!(is_close(info.normalized_time, 0.5));
}

#[test]
fn everything_can_be_animated() {
    let mut game = Game::new();
    game.scene.add_component(game.arm, "engine.sprite_renderer");
    game.scene.add_component(game.root, "engine.camera");
    game.scene.add_script(game.root, "Door");
    game.scene.edit_script(game.root, "Door", |script| {
        script.values.insert("offset".to_owned(), json!([1.0, 2.0]));
    });
    let mut clip = AnimationClip {
        loop_time: true,
        ..Default::default()
    };
    let sprites = Property::new("Arm", "engine.sprite_renderer", "sprite");
    let track = clip.value_track_mut(&sprites);
    for (time, sprite) in [(0.0, 1), (0.25, 2)] {
        track.set(time, json!({"texture": 70000, "sprite": sprite}));
    }
    for (component, path, from, to) in [
        ("engine.sprite_renderer", "color.a", 1.0, 0.0),
        ("engine.sprite_renderer", "flip_x", 0.0, 1.0),
        (OBJECT, "active", 1.0, 0.0),
    ] {
        let curve = clip.curve_mut(&Property::new("Arm", component, path));
        curve.set(0.0, from);
        curve.set(1.0, to);
    }
    for (component, path, to) in [
        ("engine.camera", "field_of_view", 90.0),
        ("script:Door", "offset.y", 4.0),
        ("script:Door", "speed", 3.0),
        ("engine.missing", "nothing", 1.0),
        (TRANSFORM, "rotation.z", 720.0),
    ] {
        let curve = clip.curve_mut(&Property::new("", component, path));
        curve.set(0.0, to);
        curve.set(1.0, to);
    }
    clip.events = [0.0, 0.5, 1.0]
        .map(|time| ClipEvent {
            time,
            function: format!("At{time}"),
            ..Default::default()
        })
        .to_vec();
    let clip = game.clip("All", &clip);
    game.start(&ControllerData::with_clip("All", clip));
    let mut defaults = ScriptDefaults::default();
    let fields = [("speed".to_owned(), json!(7))];
    defaults.0.insert("Door".to_owned(), fields.into());
    game.scene.world_mut().insert_resource(defaults);

    let output = game.update(0.6);
    let sprite = game.scene.component::<SpriteRenderer>(game.arm).unwrap();
    assert_eq!(
        sprite.sprite,
        SpriteReference {
            texture: 70000,
            sprite: 2
        }
    );
    assert!(sprite.flip_x && sprite.color.a < 0.5);
    assert!(!game.scene.object(game.arm).unwrap().active);
    let camera = game.scene.component::<Camera>(game.root).unwrap();
    assert_eq!(camera.field_of_view, 90.0);
    let names: Vec<_> = output
        .events
        .iter()
        .map(|e| e.event.function.as_str())
        .collect();
    assert_eq!(names, ["At0", "At0.5"]);
    let values: Vec<_> = output
        .values
        .iter()
        .map(|value| (value.field.as_str(), value.value.clone()))
        .collect();
    // The other axis stays as it is, and whole numbers stay whole.
    assert_eq!(values, [("offset", json!([1.0, 4.0])), ("speed", json!(3))]);
    // Only what is new is reported again. The clip starts again.
    let output = game.update(0.5);
    assert!(output.values.is_empty());
    let names: Vec<_> = output
        .events
        .iter()
        .map(|e| e.event.function.as_str())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(game.scene.object(game.arm).unwrap().active);
}

#[test]
fn scripts_change_states() {
    let mut game = Game::new();
    let clips = [("A", 1.0), ("B", 3.0)].map(|(name, x)| game.move_clip(name, "", "x", x, x));
    let mut data = ControllerData::with_clip("A", clips[0]);
    data.layers[0].add_state("B", Motion::Clip(clips[1]), [0.0; 2]);
    game.start(&data);
    let entity = game.scene.entity(game.root).unwrap();
    let b = name_hash("Base Layer.B");
    let fade = StateChange::CrossFade {
        duration: 0.5,
        is_fixed: true,
        offset: 0.0,
    };
    // Works before the first frame, too.
    game.update(0.0);
    let world = game.scene.world_mut();
    assert!(Animators::change_state(world, entity, -1, b, fade));
    assert!(!Animators::change_state(world, entity, 0, 5, fade));
    game.update(0.25);
    assert!(is_close(game.position(game.root).x, 2.0));
    let play = StateChange::Play(Some(0.5));
    Animators::change_state(game.scene.world_mut(), entity, 0, name_hash("A"), play);
    game.update(0.0);
    assert_eq!(game.position(game.root).x, 1.0);

    // A changed controller goes on where it was.
    data.layers[0].states[0].speed = 2.0;
    game.set_controller(&data);
    game.update(0.25);
    let info = Animators::state_info(game.scene.world_mut(), entity, 0, false).unwrap();
    assert!(is_close(info.normalized_time, 1.0), "{info:?}");
    Animators::stop(game.scene.world_mut());
    assert_eq!(game.update(1.0), AnimationOutput::default());
}

#[test]
fn previews_leave_nothing_behind() {
    let mut game = Game::new();
    let mut clip = AnimationClip::default();
    for (path, value) in [("rotation.y", 90.0), ("position.x", 7.0), ("scale.z", 2.0)] {
        clip.curve_mut(&Property::new("Arm", TRANSFORM, path))
            .set(0.0, value);
    }
    let clip = game.clip("Pose", &clip);
    game.scene
        .edit_component(game.arm, |transform: &mut Transform| {
            transform.rotation = Vec3::new(10.0, 270.0, 400.0);
            transform.position.y = 0.1;
        });
    let before = game.scene.snapshot();
    let entity = game.scene.entity(game.root).unwrap();
    let asset = game.library.clip(clip).unwrap().clone();
    let mut preview = ClipPreview::new(&game.scene, entity, asset);
    preview.show(&mut game.scene, 0.0);
    let arm = game.scene.component::<Transform>(game.arm).unwrap();
    assert_eq!(arm.position, Vec3::new(7.0, 0.1, 0.0));
    assert!(is_close(arm.rotation.y, 90.0));
    preview.restore(&mut game.scene);
    assert!(game.scene.snapshot() == before);
}

/// The names of the current state of the first layer, with the state machines around it.
fn state_name(game: &mut Game) -> String {
    let entity = game.scene.entity(game.root).unwrap();
    let (layers, _) = Animators::status(game.scene.world(), entity).unwrap();
    let state = layers[0].current.unwrap().state;
    let assets = game.scene.world().resource::<Assets>();
    let animator = game.scene.component::<Animator>(game.root).unwrap();
    let data = &assets.controller(animator.controller.0).unwrap().data;
    data.layers[0].full_name(data.layers[0].state(state).unwrap())
}

#[test]
fn state_machines_are_entered_and_left() {
    let mut game = Game::new();
    let mut data = ControllerData {
        parameters: ["Fight", "Strong", "Stop", "Rest", "Reset"]
            .map(|name| Parameter {
                name: name.to_owned(),
                kind: ParameterKind::Bool,
                ..Default::default()
            })
            .to_vec(),
        layers: vec![Layer {
            name: "Base".to_owned(),
            ..Default::default()
        }],
    };
    let layer = &mut data.layers[0];
    let idle = layer.add_state("Idle", Motion::None, [0.0; 2]);
    let rest = layer.add_state("Rest", Motion::None, [0.0; 2]);
    let fight = layer.add_machine(0, "Fight", [0.0; 2]);
    let combo = layer.add_machine(fight, "Combo", [0.0; 2]);
    // Names only have to be different within a state machine.
    let jab = layer.add_state_in(fight, "Idle", Motion::None, [0.0; 2]);
    let hook = layer.add_state_in(combo, "Hook", Motion::None, [0.0; 2]);
    let mut connect = |from, to, parameter: Option<&str>| {
        let conditions = parameter.map(|name| Condition {
            parameter: name.to_owned(),
            mode: ConditionMode::If,
            ..Default::default()
        });
        layer.transitions.push(Transition {
            from,
            to,
            has_exit_time: false,
            duration: 0.0,
            conditions: conditions.into_iter().collect(),
            ..Default::default()
        });
    };
    use TransitionSource as From;
    use TransitionTarget as To;
    connect(From::State(idle), To::Machine(fight), Some("Fight"));
    connect(
        From::MachineEntry(fight),
        To::Machine(combo),
        Some("Strong"),
    );
    connect(From::State(jab), To::Exit, Some("Stop"));
    connect(From::State(hook), To::Exit, Some("Stop"));
    // Leaving the inner one leads to the entry of the outer one, which leads nowhere else.
    connect(From::Machine(fight), To::State(rest), Some("Rest"));
    connect(From::Any, To::State(idle), Some("Reset"));

    game.start(&data);
    let entity = game.scene.entity(game.root).unwrap();
    let set = |game: &mut Game, values: [bool; 5]| {
        for (index, value) in values.into_iter().enumerate() {
            let value = f32::from(u8::from(value));
            Animators::set_parameter(game.scene.world_mut(), entity, index, value);
        }
        game.update(0.1);
        state_name(game)
    };
    let (on, off) = (true, false);
    assert_eq!(set(&mut game, [off; 5]), "Base.Idle");
    assert_eq!(set(&mut game, [on, off, off, off, off]), "Base.Fight.Idle");
    // Without a transition for it, the layer begins again.
    assert_eq!(set(&mut game, [off, off, on, off, off]), "Base.Idle");
    set(&mut game, [on, off, off, off, off]);
    assert_eq!(set(&mut game, [off, off, on, on, off]), "Base.Rest");
    assert_eq!(set(&mut game, [off, off, off, off, on]), "Base.Idle");
    let inner = set(&mut game, [on, on, off, off, off]);
    assert_eq!(inner, "Base.Fight.Combo.Hook");
    assert_eq!(set(&mut game, [off, off, on, off, off]), "Base.Fight.Idle");

    // Scripts can use any part of the name.
    for name in ["Hook", "Combo.Hook", "Base.Fight.Combo.Hook"] {
        let world = game.scene.world_mut();
        assert!(
            Animators::has_state(world, entity, 0, name_hash(name)),
            "{name}"
        );
    }

    // Circles in a file do not end the game.
    let layer = &mut data.layers[0];
    layer.remove_state(jab);
    layer
        .transitions
        .retain(|transition| transition.from != From::Machine(fight));
    layer.transitions.push(Transition {
        from: From::MachineEntry(combo),
        to: To::Machine(fight),
        ..Default::default()
    });
    layer.transitions.push(Transition {
        from: From::MachineEntry(fight),
        to: To::Machine(combo),
        ..Default::default()
    });
    game.set_controller(&data);
    set(&mut game, [on, off, off, off, off]);

    // Everything inside goes away with a state machine.
    let layer = &mut data.layers[0];
    layer.remove_machine(fight);
    assert_eq!((layer.machines.len(), layer.states.len()), (0, 2));
    assert!(layer.transitions.iter().all(|t| t.from == From::Any));
}
