//! Prefabs in the editor: creating them, editing them, and what is different in instances.

use std::{
    collections::VecDeque,
    mem,
    path::{Path, PathBuf},
};

use engine_project::{
    ProjectError,
    assets::{PREFAB_EXTENSION, unused_path},
};
use engine_scene::{
    ObjectId, SceneFile, SceneSnapshot,
    assets::Assets,
    components::Transform,
    engine_assets::AssetId,
    prefabs::{Difference, variant_of},
    templates::{ObjectTemplate, UiTemplate},
    ui::{CANVAS, RECT_TRANSFORM},
};

use crate::{PlayState, SceneEditor, scene_editor::UndoStep};

/// A prefab that is open instead of the scene.
pub(crate) struct PrefabStage {
    /// The scene, which comes back when the prefab is closed.
    pub waiting: WaitingScene,
    /// The object at the top of the prefab.
    pub root: ObjectId,
    /// A canvas for prefabs with user interfaces, which can only be seen on one. It does not
    /// belong to the prefab.
    canvas: Option<ObjectId>,
}

/// What [`SceneEditor`] knows about a scene that is not open at the moment.
pub(crate) struct WaitingScene {
    pub path: Option<PathBuf>,
    undo: VecDeque<UndoStep>,
    redo: Vec<UndoStep>,
    recorded: SceneSnapshot,
    saved: SceneSnapshot,
    selection: Vec<ObjectId>,
}

/// Changes a path if it is that of a moved file, or in a moved folder.
pub(crate) fn move_path(path: &mut Option<PathBuf>, from: &Path, to: &Path) {
    if let Some(old) = path
        && let Ok(rest) = old.strip_prefix(from)
    {
        // Joining an empty path would add a trailing separator.
        *path = Some(if rest.as_os_str().is_empty() {
            to.to_owned()
        } else {
            to.join(rest)
        });
    }
}

impl SceneEditor {
    // Editing prefabs

    /// Whether a prefab is open instead of a scene.
    pub fn is_prefab_open(&self) -> bool {
        self.stage.is_some()
    }

    /// The name of the scene that waits until the prefab is closed.
    pub fn waiting_scene(&self) -> Option<String> {
        let path = self.stage.as_ref()?.waiting.path.as_deref();
        Some(Self::scene_name(path))
    }

    /// The canvas that is only there to show a prefab.
    pub fn preview_canvas(&self) -> Option<ObjectId> {
        self.stage.as_ref()?.canvas
    }

    /// Opens a prefab. The scene keeps its unsaved changes until the prefab is closed;
    /// changes of a prefab that is open already are lost.
    pub(crate) fn open_prefab(&mut self, path: &Path) -> Result<(), ProjectError> {
        let file = SceneFile::read(path)?;
        self.stop();
        self.record_changes();
        let waiting = match self.stage.take() {
            Some(stage) => stage.waiting,
            None => WaitingScene {
                path: self.path.take(),
                undo: mem::take(&mut self.undo),
                redo: mem::take(&mut self.redo),
                recorded: self.recorded.clone(),
                saved: self.saved.clone(),
                selection: mem::take(&mut self.selection),
            },
        };
        self.scene.load(&file);
        let root = match self.scene.siblings(None).first() {
            Some(root) => *root,
            None => self.scene.create("Prefab", None),
        };
        let needs_canvas = self.scene.has_component(root, RECT_TRANSFORM)
            && !self.scene.has_component(root, CANVAS);
        let canvas = needs_canvas.then(|| {
            let template = ObjectTemplate::Ui(UiTemplate::Canvas);
            let canvas = template.create(&mut self.scene, None);
            self.scene.set_name(canvas, "Canvas (Preview)");
            // The template can add an Event System, which is of no use here.
            for id in self.scene.siblings(None) {
                if id != canvas && id != root {
                    self.scene.remove(id);
                }
            }
            let transform = self.scene.component::<Transform>(root).copied();
            self.scene.move_to(root, Some(canvas), None);
            if let Some(transform) = transform {
                self.scene
                    .edit_component(root, |new: &mut Transform| *new = transform);
            }
            canvas
        });
        self.stage = Some(PrefabStage {
            waiting,
            root,
            canvas,
        });
        self.start_history(Some(path.to_owned()));
        self.select(Some(root));
        Ok(())
    }

    /// Goes back to the scene. Changes of the prefab that are not saved are lost.
    pub(crate) fn close_prefab(&mut self) {
        self.stop();
        let Some(stage) = self.stage.take() else {
            return;
        };
        let waiting = stage.waiting;
        self.scene.refresh_prefabs();
        self.scene.restore(&waiting.recorded);
        self.path = waiting.path;
        self.undo = waiting.undo;
        self.redo = waiting.redo;
        self.recorded = self.scene.snapshot_changes(&mut self.snapshot_cache);
        self.recorded_revision = self.scene.revision();
        self.saved = self.scene.update_snapshot(&waiting.saved);
        self.dirty = self.recorded != self.saved;
        self.selected_assets.clear();
        self.selection = waiting.selection;
    }

    pub(crate) fn write_prefab(&mut self, path: &Path, root: ObjectId) -> Result<(), ProjectError> {
        if let Some(file) = self.scene.to_prefab_file(root) {
            self.write_prefab_file(path, &file)?;
        }
        Ok(())
    }

    fn write_prefab_file(
        &mut self,
        path: &Path,
        file: &SceneFile,
    ) -> Result<AssetId, ProjectError> {
        let mut assets = self.scene.world_mut().resource_mut::<Assets>();
        assets.write_asset(path, file)
    }

    /// Whether an object has to stay where it is, because the open prefab needs it.
    pub fn is_stage_object(&self, id: ObjectId) -> bool {
        self.stage
            .as_ref()
            .is_some_and(|stage| stage.root == id || stage.canvas == Some(id))
    }

    /// Moves objects that were created next to the first object of a prefab below it.
    pub(crate) fn keep_one_root(&mut self) {
        let Some(stage) = &self.stage else {
            return;
        };
        let (root, canvas) = (stage.root, stage.canvas);
        let mut others = self.scene.siblings(None);
        if let Some(canvas) = canvas {
            others.extend(self.scene.siblings(Some(canvas)));
        }
        for id in others {
            if id != root && Some(id) != canvas {
                self.scene.move_to(id, Some(root), None);
            }
        }
    }

    /// Whether adding an instance of a prefab would put the open prefab into itself. Tells
    /// the user.
    pub(crate) fn would_contain_itself(&mut self, prefab: AssetId) -> bool {
        if self.stage.is_none() {
            return false;
        }
        let open = self
            .path
            .as_deref()
            .and_then(|path| self.assets().id_at(path));
        let result = open.is_some_and(|open| self.scene.prefab_uses(prefab, open));
        if result {
            log::error!("a prefab cannot contain itself");
        }
        result
    }

    // Instances

    /// Changes the instances of prefabs whose files have changed. This is not a change of the
    /// scene that has to be saved or can be undone.
    pub(crate) fn update_prefabs(&mut self) {
        if self.state != PlayState::Stopped {
            return;
        }
        self.record_changes();
        if self.scene.refresh_prefabs() {
            self.prefabs_changed();
        }
    }

    /// The recorded states get the new prefabs, too.
    fn prefabs_changed(&mut self) {
        self.recorded = self.scene.snapshot_changes(&mut self.snapshot_cache);
        self.recorded_revision = self.scene.revision();
        self.saved = self.scene.update_snapshot(&self.saved);
        self.dirty = self.recorded != self.saved;
    }

    /// Adds an instance of a prefab and selects it. Reports problems in the log.
    pub fn create_instance(
        &mut self,
        prefab: AssetId,
        parent: Option<ObjectId>,
    ) -> Option<ObjectId> {
        if self.would_contain_itself(prefab) {
            return None;
        }
        match self.scene.instantiate_prefab(prefab, parent) {
            Ok(id) => {
                let name = self
                    .assets()
                    .prefab(prefab)
                    .map(|prefab| prefab.name.clone());
                if let Some(name) = name {
                    self.scene.set_name(id, &name);
                }
                self.select(Some(id));
                Some(id)
            }
            Err(error) => {
                log::error!("could not use the prefab: {error}");
                None
            }
        }
    }

    /// Makes a prefab from an object with everything below it, which becomes the first
    /// instance. An object that is an instance already gives a variant. Returns the file.
    pub fn create_prefab(&mut self, id: ObjectId, folder: &Path) -> Result<PathBuf, ProjectError> {
        let name = self.scene.object(id).map(|object| object.name.clone());
        let mut name = file_name(&name.unwrap_or_default(), "Prefab");
        let base = self.scene.prefab_of(id);
        if let Some(base) = base.and_then(|base| self.assets().prefab(base))
            && base.name == name
        {
            name += " Variant";
        }
        let path = unused_path(folder, &name, Some(PREFAB_EXTENSION));
        if let Some(update) = self.scene.create_prefab(id) {
            let prefab = self.write_prefab_file(&path, &update.file)?;
            self.scene.link_to_prefab(&update, prefab);
        }
        Ok(path)
    }

    /// Makes a prefab that is like another one until it is changed. Returns the file.
    pub fn create_variant(&mut self, base: AssetId) -> Result<Option<PathBuf>, ProjectError> {
        let Some(base) = self.assets().prefab(base).cloned() else {
            return Ok(None);
        };
        let name = format!("{} Variant", base.name);
        let folder = base.path.parent().unwrap_or(&base.path);
        let path = unused_path(folder, &name, Some(PREFAB_EXTENSION));
        self.write_prefab_file(&path, &variant_of(base.id, &name))?;
        Ok(Some(path))
    }

    /// Makes parts of an instance like the prefab again.
    pub fn revert_instance(&mut self, root: ObjectId, differences: &[Difference]) {
        self.scene.revert_to_prefab(root, differences);
    }

    /// Changes the prefab, and with it all other instances, to what is different in this
    /// one. The file is written at once, so this cannot be undone.
    pub fn apply_instance(
        &mut self,
        root: ObjectId,
        differences: &[Difference],
    ) -> Result<(), ProjectError> {
        self.stop();
        self.record_changes();
        let path = self
            .scene
            .prefab_of(root)
            .and_then(|prefab| Some(self.assets().prefab(prefab)?.path.clone()));
        let Some(path) = path else {
            log::error!("the file of the prefab does not exist any more");
            return Ok(());
        };
        let Some(update) = self.scene.apply_to_prefab(root, differences) else {
            return Ok(());
        };
        self.write_prefab_file(&path, &update.file)?;
        self.scene.finish_update(&update);
        self.prefabs_changed();
        if update.has_added() {
            // Going back would add these objects to the instance a second time.
            self.undo.clear();
            self.redo.clear();
        }
        Ok(())
    }
}

/// A name without what files must not have in theirs. `usual` is for names without anything
/// else.
pub(crate) fn file_name(name: &str, usual: &str) -> String {
    let is_allowed = |c: char| c.is_alphanumeric() || " _-.()".contains(c);
    let name: String = name
        .chars()
        .map(|c| if is_allowed(c) { c } else { '_' })
        .collect();
    match name.trim_matches([' ', '.']) {
        "" => usual.to_owned(),
        name => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, sync::Arc};

    use engine_scene::{
        ComponentRegistry, bevy_ecs::schedule::Schedule, components::MeshRenderer, glam::Vec3,
        mesh::PrimitiveMesh,
    };

    use super::*;

    struct TestFolder(PathBuf);

    impl TestFolder {
        fn new(name: &str) -> Self {
            let name = format!("engine_stage_{name}_{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            fs::create_dir_all(folder.join("Assets")).unwrap();
            Self(folder)
        }

        fn assets(&self) -> PathBuf {
            self.0.join("Assets")
        }

        fn editor(&self) -> SceneEditor {
            let registry = Arc::new(ComponentRegistry::with_engine_components());
            let mut editor = SceneEditor::new(registry, Schedule::default());
            editor.open_project(&self.0, self.assets());
            editor
        }
    }

    impl Drop for TestFolder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn green(editor: &SceneEditor, id: ObjectId) -> f32 {
        let renderer = editor.scene().component::<MeshRenderer>(id);
        renderer.unwrap().color.g
    }

    fn set_green(editor: &mut SceneEditor, id: ObjectId, green: f32) {
        let scene = editor.scene_mut();
        scene.edit_component(id, |renderer: &mut MeshRenderer| renderer.color.g = green);
        editor.record_changes();
    }

    #[test]
    fn a_prefab_is_edited_while_the_scene_waits() {
        let folder = TestFolder::new("edit");
        let mut editor = folder.editor();
        let scene_path = folder.assets().join("Main.scene");
        editor.save(&scene_path).unwrap();
        let cube = editor.create(ObjectTemplate::Mesh(PrimitiveMesh::Cube), None);
        editor.record_changes();
        let path = editor.create_prefab(cube, &folder.assets()).unwrap();
        let prefab = editor.scene().prefab_of(cube).unwrap();
        let other = editor.create_instance(prefab, None).unwrap();
        editor.record_changes();
        set_green(&mut editor, other, 0.5);
        assert!(editor.is_dirty());

        editor.open_prefab(&path).unwrap();
        assert_eq!(editor.waiting_scene().unwrap(), "Main");
        assert!(!editor.is_dirty() && !editor.can_undo());
        let root = editor.scene().siblings(None)[0];
        set_green(&mut editor, root, 0.25);
        // Everything is below the first object, and that stays.
        let added = editor.create(ObjectTemplate::Empty, None);
        editor.record_changes();
        assert_eq!(editor.scene().parent(added), Some(root));
        editor.select(Some(root));
        editor.delete_selection();
        assert!(editor.scene().contains(root));
        assert_eq!(editor.create_instance(prefab, None), None);
        editor.save(&path).unwrap();
        assert!(!editor.is_dirty());
        editor.close_prefab();

        assert_eq!(editor.path(), Some(scene_path.as_path()));
        assert!(editor.is_dirty());
        assert_eq!((green(&editor, cube), green(&editor, other)), (0.25, 0.5));
        assert_eq!(editor.scene().siblings(Some(other)).len(), 1);
        // Undo concerns only the scene, whose steps have the new prefab.
        editor.undo();
        assert_eq!(green(&editor, other), 0.25);
        assert_eq!(editor.scene().siblings(Some(other)).len(), 1);
        editor.redo();
        assert_eq!(green(&editor, other), 0.5);

        let differences = editor.scene().prefab_differences(other);
        editor.save(&scene_path).unwrap();
        editor.apply_instance(other, &differences).unwrap();
        assert_eq!(green(&editor, cube), 0.5);
        // The other instance has less to store now.
        assert!(editor.scene().prefab_differences(other).is_empty());

        // Changes that are not saved are gone.
        editor.open_prefab(&path).unwrap();
        let root = editor.scene().siblings(None)[0];
        set_green(&mut editor, root, 0.0);
        editor.close_prefab();
        assert_eq!(green(&editor, cube), 0.5);
    }

    #[test]
    fn elements_of_user_interfaces_get_a_canvas_to_be_seen_on() {
        let folder = TestFolder::new("ui");
        let mut editor = folder.editor();
        let button = editor.create(ObjectTemplate::Ui(UiTemplate::Button), None);
        let count = editor.scene().descendants(Some(button)).len();
        let path = editor.create_prefab(button, &folder.assets()).unwrap();
        editor.open_prefab(&path).unwrap();
        let canvas = editor.preview_canvas().unwrap();
        let root = editor.scene().siblings(Some(canvas))[0];
        editor
            .scene_mut()
            .edit_component(root, |t: &mut Transform| t.scale = Vec3::splat(2.0));
        editor.save(&path).unwrap();
        editor.close_prefab();
        assert_eq!(editor.scene().descendants(Some(button)).len(), count);
        let transform = editor.scene().component::<Transform>(button).unwrap();
        assert_eq!(transform.scale, Vec3::splat(2.0));
    }

    #[test]
    fn variants_get_names_of_their_own() {
        let folder = TestFolder::new("variant");
        let mut editor = folder.editor();
        let id = editor.create(ObjectTemplate::Empty, None);
        editor.scene_mut().set_name(id, "A/B");
        let path = editor.create_prefab(id, &folder.assets()).unwrap();
        assert_eq!(path.file_name().unwrap(), "A_B.prefab");
        let base = editor.scene().prefab_of(id).unwrap();
        let variant = editor.create_variant(base).unwrap().unwrap();
        assert_eq!(variant.file_name().unwrap(), "A_B Variant.prefab");
        editor.scene_mut().set_name(id, "A_B");
        let second = editor.create_prefab(id, &folder.assets()).unwrap();
        assert_ne!(second, variant);
        let id = editor.scene().prefab_of(id).unwrap();
        assert_eq!(editor.scene_mut().prefab_base(id), Some(base));
    }
}
