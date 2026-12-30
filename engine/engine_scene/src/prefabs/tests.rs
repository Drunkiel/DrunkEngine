use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
};

use engine_assets::AssetLibrary;
use glam::{Vec3, vec3};
use serde_json::json;

use super::*;
use crate::{
    ComponentRegistry, ObjectReference,
    components::{Camera, MeshRenderer, Transform},
    object_reference,
    physics::HingeJoint,
    referenced_object,
};

const RENDERER: &str = "engine.mesh_renderer";
const LIGHT: &str = "engine.point_light";

/// A scene in a project of its own.
struct Project {
    folder: PathBuf,
    scene: Scene,
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Project {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = format!("engine_prefabs_{}_{number}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        fs::create_dir_all(&folder).unwrap();
        let scene = Scene::new(Arc::new(ComponentRegistry::with_engine_components()));
        let mut project = Self { folder, scene };
        project.scene = project.other_scene();
        project
    }

    /// A scene as after opening the project again.
    fn other_scene(&self) -> Scene {
        let mut scene = Scene::new(Arc::new(ComponentRegistry::with_engine_components()));
        let library = AssetLibrary::open(self.folder.clone());
        scene.world_mut().insert_resource(Assets::new(library));
        scene
    }

    fn write(&mut self, name: &str, file: &SceneFile) -> AssetId {
        let path = self.folder.join(format!("{name}.prefab"));
        let mut assets = self.scene.world_mut().resource_mut::<Assets>();
        assets.write_asset(&path, file).unwrap()
    }

    /// Makes a prefab from an object of the scene.
    fn create(&mut self, name: &str, id: ObjectId) -> AssetId {
        let update = self.scene.create_prefab(id).unwrap();
        let asset = self.write(name, &update.file);
        self.scene.link_to_prefab(&update, asset);
        asset
    }

    /// Changes the file of a prefab as the user does after opening it.
    fn edit(&mut self, name: &str, edit: impl FnOnce(&mut Scene, ObjectId)) {
        let mut stage = self.other_scene();
        let path = self.folder.join(format!("{name}.prefab"));
        stage.load(&SceneFile::read(&path).unwrap());
        let root = stage.siblings(None)[0];
        edit(&mut stage, root);
        let file = stage.to_prefab_file(root).unwrap();
        self.write(name, &file);
        self.scene.refresh_prefabs();
        self.check();
    }

    /// Writing and reading the scene must not change anything.
    fn check(&mut self) {
        let file = self.scene.to_file();
        let mut other = self.other_scene();
        let text = serde_json::to_string(&file).unwrap();
        other.load(&serde_json::from_str(&text).unwrap());
        assert_eq!(other.snapshot(), self.scene.snapshot());
        assert_eq!(other.to_file(), file);
    }

    fn find(&self, parent: ObjectId, name: &str) -> ObjectId {
        find(&self.scene, parent, name)
    }
}

fn find(scene: &Scene, parent: ObjectId, name: &str) -> ObjectId {
    let objects = scene.descendants(Some(parent));
    let is_found = |id: &ObjectId| scene.object(*id).unwrap().name == name;
    objects.into_iter().find(is_found).unwrap()
}

fn position(scene: &Scene, id: ObjectId) -> Vec3 {
    scene.component::<Transform>(id).unwrap().position
}

fn move_to(scene: &mut Scene, id: ObjectId, position: Vec3) {
    scene.edit_component(id, |t: &mut Transform| t.position = position);
}

fn red(scene: &Scene, id: ObjectId) -> f32 {
    scene.component::<MeshRenderer>(id).unwrap().color.r
}

fn set_red(scene: &mut Scene, id: ObjectId, red: f32) {
    scene.edit_component(id, |r: &mut MeshRenderer| r.color.r = red);
}

fn set_shadows(scene: &mut Scene, id: ObjectId, shadows: bool) {
    scene.edit_component(id, |r: &mut MeshRenderer| r.cast_shadows = shadows);
}

/// A house with a door and two windows, and a script that refers to the door.
fn house(scene: &mut Scene) -> ObjectId {
    let house = scene.create("House", None);
    move_to(scene, house, vec3(5.0, 0.0, 0.0));
    for name in ["Door", "Window", "Roof"] {
        let part = scene.create(name, Some(house));
        scene.add_component(part, RENDERER);
        move_to(scene, part, Vec3::Y);
    }
    let door = find(scene, house, "Door");
    scene.add_script(house, "Owner");
    scene.edit_script(house, "Owner", |script| {
        script
            .values
            .insert("door".to_owned(), object_reference(door));
        script.values.insert("rooms".to_owned(), json!(3));
    });
    house
}

#[test]
fn a_change_of_the_prefab_changes_all_instances() {
    let mut project = Project::new();
    let first = house(&mut project.scene);
    let asset = project.create("House", first);
    assert_eq!(project.scene.prefab_of(first), Some(asset));
    // The object stays where it is; the prefab is at the origin.
    assert_eq!(position(&project.scene, first), vec3(5.0, 0.0, 0.0));
    assert!(project.scene.prefab_differences(first).is_empty());

    let mut houses = vec![first];
    for x in 0..3 {
        let id = project.scene.instantiate_prefab(asset, None).unwrap();
        move_to(&mut project.scene, id, vec3(x as f32, 0.0, 1.0));
        houses.push(id);
    }
    houses.push(project.scene.duplicate(houses[1]).unwrap());
    project.check();
    // One entry for each house.
    assert_eq!(project.scene.to_file().objects.len(), 5);

    // One of them is different.
    let window = project.find(houses[2], "Window");
    set_red(&mut project.scene, window, 0.25);
    project.scene.set_name(houses[2], "Red House");
    let ids = project.scene.descendants(None);
    project.edit("House", |stage, root| {
        assert_eq!(position(stage, root), Vec3::ZERO);
        stage.add_script(root, "Smoke");
        stage.edit_script(root, "Owner", |s| s.values["rooms"] = json!(4));
        let window = find(stage, root, "Window");
        set_red(stage, window, 0.5);
        set_shadows(stage, window, false);
        stage.add_component(window, LIGHT);
        let roof = find(stage, root, "Roof");
        stage.remove(roof);
        let garden = stage.create("Garden", Some(root));
        let tree = stage.create("Tree", Some(garden));
        stage.add_component(tree, RENDERER);
    });
    for (index, house) in houses.iter().enumerate() {
        let scene = &project.scene;
        let classes: Vec<_> = scene.scripts(*house).iter().map(|s| &s.class).collect();
        assert_eq!(classes, ["Owner", "Smoke"]);
        let owner = &scene.scripts(*house)[0].values;
        assert_eq!(owner["rooms"], json!(4));
        // Each script refers to the door of its own house.
        let door = referenced_object(&owner["door"]).unwrap();
        assert_eq!(scene.parent(door), Some(*house));
        let window = project.find(*house, "Window");
        assert_eq!(red(scene, window), if index == 2 { 0.25 } else { 0.5 });
        assert!(
            !scene
                .component::<MeshRenderer>(window)
                .unwrap()
                .cast_shadows
        );
        assert!(scene.has_component(window, LIGHT));
        let tree = project.find(*house, "Tree");
        let garden = scene.parent(tree).unwrap();
        assert_eq!(scene.parent(garden), Some(*house));
        assert_eq!(scene.descendants(Some(*house)).len(), 5);
    }
    assert_eq!(position(&project.scene, houses[3]), vec3(2.0, 0.0, 1.0));
    let object = project.scene.object(houses[2]).unwrap();
    assert_eq!(object.name, "Red House");
    // Everything that was there keeps its id.
    let kept = ids.iter().filter(|id| project.scene.contains(**id)).count();
    assert_eq!(kept, ids.len() - houses.len());
}

#[test]
fn variants_follow_their_base_and_keep_their_own_changes() {
    let mut project = Project::new();
    let first = house(&mut project.scene);
    let base = project.create("House", first);
    let blue = project.write("Blue House", &variant_of(base, "Blue House"));
    project.edit("Blue House", |stage, root| {
        assert_eq!(stage.descendants(None).len(), 4);
        let window = find(stage, root, "Window");
        set_red(stage, window, 0.0);
        let lamp = stage.create("Lamp", Some(root));
        stage.add_component(lamp, LIGHT);
    });
    assert_eq!(project.scene.prefab_base(blue), Some(base));
    assert_eq!(project.scene.prefab_base(base), None);
    assert!(project.scene.prefab_uses(blue, base));
    assert!(!project.scene.prefab_uses(base, blue));

    // A variant of the variant.
    let tall = project.write("Tall House", &variant_of(blue, "Tall House"));
    project.edit("Tall House", |stage, root| {
        stage.edit_component(root, |t: &mut Transform| t.scale.y = 2.0);
    });
    let blue = project.scene.instantiate_prefab(blue, None).unwrap();
    let tall = project.scene.instantiate_prefab(tall, None).unwrap();

    project.edit("House", |stage, root| {
        stage.add_script(root, "Smoke");
        let window = find(stage, root, "Window");
        set_red(stage, window, 0.7);
        set_shadows(stage, window, false);
    });
    for (house, color, count) in [(first, 0.7, 4), (blue, 0.0, 5), (tall, 0.0, 5)] {
        assert_eq!(project.scene.scripts(house).len(), 2);
        let window = project.find(house, "Window");
        assert_eq!(red(&project.scene, window), color);
        let renderer = project.scene.component::<MeshRenderer>(window).unwrap();
        assert!(!renderer.cast_shadows);
        assert_eq!(project.scene.descendants(Some(house)).len(), count);
        assert!(project.scene.prefab_differences(house).is_empty());
    }
    let transform = project.scene.component::<Transform>(tall).unwrap();
    assert_eq!(transform.scale, vec3(1.0, 2.0, 1.0));

    // Without the variant, what it is based on is left.
    let window = project.find(blue, "Window");
    project.scene.unpack_prefab(blue);
    assert_eq!(project.scene.prefab_of(blue), Some(base));
    let differences = project.scene.prefab_differences(blue);
    let lamp = project.find(blue, "Lamp");
    assert_eq!(
        differences,
        [
            Difference::Value {
                object: window,
                path: "components/engine.mesh_renderer/color/r".to_owned()
            },
            Difference::AddedObject(lamp),
        ]
    );
    project.check();
    project.scene.unpack_prefab(blue);
    assert_eq!(project.scene.prefab_of(blue), None);
    assert!(!project.scene.is_prefab_part(window));
}

#[test]
fn prefabs_can_contain_prefabs() {
    let mut project = Project::new();
    let first = house(&mut project.scene);
    let house = project.create("House", first);
    let street = project.scene.create("Street", None);
    for z in 0..2 {
        let id = project.scene.instantiate_prefab(house, Some(street));
        move_to(&mut project.scene, id.unwrap(), vec3(0.0, 0.0, z as f32));
    }
    let second = project.scene.siblings(Some(street))[1];
    let door = project.find(second, "Door");
    set_red(&mut project.scene, door, 0.1);
    let street_prefab = project.create("Street", street);
    let other = project.scene.instantiate_prefab(street_prefab, None);
    let other = other.unwrap();

    // Twice, because objects that were added have no ids in the file of the street.
    for (step, name) in ["Chimney", "Balcony"].into_iter().enumerate() {
        project.edit("House", |stage, root| {
            stage.create(name, Some(root));
        });
        for street in [street, other] {
            assert_eq!(project.scene.descendants(Some(street)).len(), 11 + step * 2);
            let houses = project.scene.siblings(Some(street));
            let door = project.find(houses[1], "Door");
            assert_eq!(red(&project.scene, door), 0.1);
            assert_eq!(position(&project.scene, houses[1]), Vec3::Z);
        }
        if step == 0 {
            // A difference in an object without an id in the file of the street.
            let chimney = project.find(other, "Chimney");
            project.scene.add_component(chimney, LIGHT);
            project.edit("Street", |stage, root| {
                stage.create("Lamp", Some(root));
            });
            let chimney = project.find(other, "Chimney");
            assert!(project.scene.has_component(chimney, LIGHT));
            let lamp = project.find(other, "Lamp");
            project.scene.remove(lamp);
            let lamp = project.find(street, "Lamp");
            project.scene.remove(lamp);
        }
    }
    // The second house of a street that is no prefab any more is still one.
    project.scene.unpack_prefab(other);
    let houses = project.scene.siblings(Some(other));
    assert_eq!(project.scene.prefab_of(houses[1]), Some(house));
    project.check();
}

#[test]
fn objects_that_users_add_stay_in_their_place() {
    let mut project = Project::new();
    let house = house(&mut project.scene);
    project.create("House", house);
    let sign = project.scene.create("Sign", None);
    project.scene.move_to(sign, Some(house), Some(1));
    let handle = project.scene.create("Handle", None);
    let door = project.find(house, "Door");
    project.scene.move_to(handle, Some(door), None);
    let names = |scene: &Scene| -> Vec<_> {
        let children = scene.siblings(Some(house)).into_iter();
        let name = |id| scene.object(id).unwrap().name.clone();
        children.map(name).collect()
    };
    project.check();
    assert_eq!(names(&project.scene), ["Door", "Sign", "Window", "Roof"]);
    project.edit("House", |stage, root| {
        let door = find(stage, root, "Door");
        stage.remove(door);
    });
    // The handle has lost its door.
    assert_eq!(project.scene.parent(handle), Some(house));
    assert!(project.scene.contains(sign));
    assert!(project.scene.prefab_of(sign).is_none());
}

#[test]
fn differences_can_be_applied_and_reverted() {
    let mut project = Project::new();
    let first = house(&mut project.scene);
    let asset = project.create("House", first);
    let second = project.scene.instantiate_prefab(asset, None).unwrap();
    let variant = project.write("Variant", &variant_of(asset, "Variant"));
    let third = project.scene.instantiate_prefab(variant, None).unwrap();

    let change = |project: &mut Project, house| {
        let scene = &mut project.scene;
        let door = find(scene, house, "Door");
        set_red(scene, door, 0.3);
        scene.add_script(house, "Smoke");
        scene.edit_script(house, "Owner", |s| s.values["rooms"] = json!(9));
        let roof = find(scene, house, "Roof");
        scene.remove(roof);
        let lamp = scene.create("Lamp", Some(door));
        scene.add_component(lamp, "engine.hinge_joint");
        scene.edit_component(lamp, |joint: &mut HingeJoint| {
            joint.connected_body = ObjectReference::new(Some(door));
        });
        scene.set_layer(house, 3);
    };
    change(&mut project, first);
    project.check();
    let differences = project.scene.prefab_differences(first);
    let titles: Vec<_> = differences
        .iter()
        .map(|d| project.scene.describe_difference(first, d))
        .collect();
    let titles: Vec<_> = titles
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    assert_eq!(
        titles,
        [
            ("House", "Layer"),
            ("House", "Owner, Rooms"),
            ("House", "Smoke (Script)"),
            ("Door", "Mesh Renderer, Color"),
            ("Lamp", "Added object"),
            ("Roof", "Removed object"),
        ]
    );

    let before = project.scene.snapshot();
    project.scene.revert_to_prefab(first, &differences[..3]);
    assert_eq!(project.scene.prefab_differences(first), differences[3..]);
    project.scene.revert_to_prefab(first, &differences[3..]);
    assert!(project.scene.prefab_differences(first).is_empty());
    assert_eq!(project.scene.descendants(Some(first)).len(), 4);
    assert_eq!(position(&project.scene, first), vec3(5.0, 0.0, 0.0));

    // Applying changes the others, also the variant.
    project.scene.restore(&before);
    let update = project.scene.apply_to_prefab(first, &differences).unwrap();
    project.write("House", &update.file);
    project.scene.finish_update(&update);
    for house in [first, second, third] {
        assert!(project.scene.prefab_differences(house).is_empty());
        assert_eq!(project.scene.descendants(Some(house)).len(), 4);
        let lamp = project.find(house, "Lamp");
        let door = project.find(house, "Door");
        assert_eq!(project.scene.parent(lamp), Some(door));
        let joint = project.scene.component::<HingeJoint>(lamp).unwrap();
        assert_eq!(joint.connected_body.get(), Some(door));
        assert_eq!(project.scene.object(house).unwrap().layer, 3);
        assert_eq!(red(&project.scene, door), 0.3);
    }
    project.check();

    // Only one of several, to the variant.
    let door = project.find(third, "Door");
    set_red(&mut project.scene, door, 0.9);
    set_shadows(&mut project.scene, door, false);
    let differences = project.scene.prefab_differences(third);
    assert_eq!(differences.len(), 2);
    let update = project.scene.apply_to_prefab(third, &differences[..1]);
    let update = update.unwrap();
    project.write("Variant", &update.file);
    project.scene.finish_update(&update);
    assert_eq!(project.scene.prefab_differences(third), differences[1..]);
    let door = project.find(second, "Door");
    assert!(
        project
            .scene
            .component::<MeshRenderer>(door)
            .unwrap()
            .cast_shadows
    );
}

#[test]
fn old_snapshots_get_the_new_prefab() {
    let mut project = Project::new();
    let first = house(&mut project.scene);
    project.create("House", first);
    let window = project.find(first, "Window");
    let before = project.scene.snapshot();
    let copy = project.scene.copy(first).unwrap();
    set_red(&mut project.scene, window, 0.2);
    project.edit("House", |stage, root| {
        stage.add_script(root, "Smoke");
        let window = find(stage, root, "Window");
        set_red(stage, window, 0.6);
    });
    assert_eq!(red(&project.scene, window), 0.2);
    let current = project.scene.snapshot();
    project.scene.restore_changes(&current, &before);
    assert_eq!(red(&project.scene, window), 0.6);
    assert_eq!(project.scene.scripts(first).len(), 2);
    let pasted = project.scene.paste(&copy, None).unwrap();
    assert_eq!(project.scene.scripts(pasted).len(), 2);
    assert!(project.scene.prefab_differences(pasted).is_empty());

    // Part of an instance is an ordinary object.
    let copy = project.scene.copy(window).unwrap();
    let pasted = project.scene.paste(&copy, None).unwrap();
    assert_eq!(project.scene.prefab_link(pasted), None);
    project.check();
}

#[test]
fn missing_prefabs_are_kept_in_the_file() {
    let mut project = Project::new();
    let first = house(&mut project.scene);
    project.create("House", first);
    let door = project.find(first, "Door");
    set_red(&mut project.scene, door, 0.4);
    let handle = project.scene.create("Handle", Some(door));
    project.scene.create("Knob", Some(handle));
    let expected = project.scene.snapshot();
    let file = project.scene.to_file();

    let path = project.folder.join("House.prefab");
    let hidden = project.folder.join("House.backup");
    fs::rename(&path, &hidden).unwrap();
    let mut other = project.other_scene();
    other.load(&file);
    assert_eq!(other.descendants(None), [first]);
    assert!(other.is_missing_prefab(first));
    move_to(&mut other, first, Vec3::ZERO);
    assert_eq!(other.to_file(), {
        let mut again = project.other_scene();
        again.load(&other.to_file());
        again.to_file()
    });

    fs::rename(&hidden, &path).unwrap();
    let mut assets = other.world_mut().resource_mut::<Assets>();
    let changes = assets.check().unwrap();
    assets.apply(changes);
    assert!(other.refresh_prefabs());
    assert_eq!(other.snapshot(), expected);
}

#[test]
fn a_prefab_cannot_contain_itself() {
    let mut project = Project::new();
    let first = house(&mut project.scene);
    let a = project.create("A", first);
    let b = project.write("B", &variant_of(a, "B"));
    project.write("A", &variant_of(b, "A"));
    let mut other = project.other_scene();
    // Whichever is read first, the end is reached.
    let id = other.instantiate_prefab(a, None).unwrap();
    assert_eq!(other.descendants(Some(id)).len(), 1);
}

#[test]
fn cameras_and_defaults_are_no_differences() {
    // Files made by hand or by older versions do not have all fields.
    let mut project = Project::new();
    let file: SceneFile = serde_json::from_value(json!({
        "format_version": 5,
        "objects": [{ "id": 1, "name": "Eye", "components": { "engine.camera": {} } }]
    }))
    .unwrap();
    let asset = project.write("Eye", &file);
    let id = project.scene.instantiate_prefab(asset, None).unwrap();
    assert!(project.scene.prefab_differences(id).is_empty());
    project
        .scene
        .edit_component(id, |camera: &mut Camera| camera.field_of_view = 20.0);
    assert_eq!(project.scene.prefab_differences(id).len(), 1);
    project.check();
}
