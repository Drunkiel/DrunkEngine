//! The clip that is open in the Animation window: showing it on the objects of the scene, and
//! turning changes of these objects into keys.

use std::{
    collections::HashSet,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use engine_animation::ClipPreview;
use engine_project::{
    ProjectError,
    assets::{CLIP_EXTENSION, CONTROLLER_EXTENSION, unused_path},
};
use engine_scene::{
    ObjectId,
    animation::{ANIMATOR, Animator, Capture, CapturedChange, FieldKind, FieldValue, path_below},
    assets::{ControllerReference, SpriteReference},
    components::Transform,
    engine_assets::animation::{
        AnimationClip, ClipAsset, ClipReference, ControllerData, Motion, Property, SCRIPT_PREFIX,
        SPRITE_FRAME_RATE, Tangents,
    },
    sprites::SpriteRenderer,
};
use serde_json::{Value, json};

use crate::{PlayState, SceneEditor, prefab_stage::file_name};

/// The clip is not shown any more when no window has used it for this long.
const TIMEOUT: Duration = Duration::from_secs(1);

const TRANSFORM: &str = "engine.transform";

/// A clip that is being edited on an object of the scene.
pub struct AnimationSession {
    /// The object with the Animator. `None` if no object of the scene uses the clip: its keys
    /// can be edited, but not shown on anything.
    root: Option<ObjectId>,
    reference: ClipReference,
    /// `None` for clips in models, which cannot be changed.
    path: Option<PathBuf>,
    /// That of the file which the clip was read from.
    version: u64,
    clip: Arc<ClipAsset>,
    /// Clips of models with curves, so that windows can show their keys. They are played from
    /// `clip`.
    curves: Option<AnimationClip>,
    is_changed: bool,
    /// In seconds.
    pub time: f32,
    /// Shows the clip in the scene.
    pub is_previewing: bool,
    /// Changes of objects become keys.
    pub is_recording: bool,
    used_at: Instant,
    shown: Option<Shown>,
}

/// While the objects have the values of the clip, between two calls in a frame.
struct Shown {
    preview: ClipPreview,
    capture: Capture,
    revision_before: u64,
    revision_after: u64,
}

impl AnimationSession {
    pub fn root(&self) -> Option<ObjectId> {
        self.root
    }

    pub fn reference(&self) -> ClipReference {
        self.reference
    }

    /// Whether the clip can be changed.
    pub fn is_editable(&self) -> bool {
        self.path.is_some()
    }

    pub fn name(&self) -> &str {
        &self.clip.name
    }

    pub fn clip(&self) -> &AnimationClip {
        self.curves.as_ref().unwrap_or(&self.clip.clip)
    }

    /// Changes the clip. It is written, as one step for Undo, when the user has finished.
    pub fn edit(&mut self, edit: impl FnOnce(&mut AnimationClip)) {
        if self.path.is_none() {
            return;
        }
        let mut clip = self.clip.clip.clone();
        edit(&mut clip);
        if clip != self.clip.clip {
            let asset = Arc::make_mut(&mut self.clip);
            asset.length = clip.length();
            asset.clip = clip;
            self.is_changed = true;
        }
    }

    /// Adds a key for a value at the current time. A new curve also gets `old` at its start.
    pub fn record(
        &mut self,
        target: &Property,
        kind: &FieldKind,
        old: &FieldValue,
        new: &FieldValue,
    ) {
        let time = self.time;
        self.edit(|clip| match (old, new) {
            (FieldValue::Number(old), FieldValue::Number(new)) => {
                let is_angle = target.component == TRANSFORM && target.split().0 == "rotation";
                let curve = clip.curve_mut(target);
                if curve.keys().is_empty() && time > 0.0 {
                    curve.set(0.0, *old);
                }
                let mut value = *new;
                if is_angle && !curve.keys().is_empty() {
                    // The shortest way from where the curve is.
                    let current = curve.at(time);
                    value -= ((value - current) / 360.0).round() * 360.0;
                }
                let index = curve.set(time, value);
                if *kind != FieldKind::Number {
                    curve.edit(|keys| {
                        keys[index].tangents = Tangents::Constant;
                    });
                }
            }
            (FieldValue::Other(old), FieldValue::Other(new)) => {
                let track = clip.value_track_mut(target);
                if track.keys.is_empty() && time > 0.0 {
                    track.set(0.0, old.clone());
                }
                track.set(time, new.clone());
            }
            _ => {}
        });
    }
}

impl SceneEditor {
    /// The clip that is being edited.
    pub fn animation(&self) -> Option<&AnimationSession> {
        self.animation.as_ref()
    }

    /// Keeps the clip in the scene while windows use it.
    pub fn animation_mut(&mut self) -> Option<&mut AnimationSession> {
        let session = self.animation.as_mut()?;
        session.used_at = Instant::now();
        Some(session)
    }

    /// Starts to edit a clip on an object, or goes on if it is open already.
    pub fn open_animation(&mut self, root: impl Into<Option<ObjectId>>, reference: ClipReference) {
        let root = root.into();
        let is_open =
            |session: &AnimationSession| session.root == root && session.reference == reference;
        if self.animation.as_ref().is_some_and(is_open) {
            return;
        }
        let old = self.close_animation();
        let Some(clip) = self.assets().clip(reference).cloned() else {
            return;
        };
        self.animation = Some(AnimationSession {
            root,
            reference,
            path: clip.path.clone(),
            version: clip.version,
            curves: curves_of(&clip.clip),
            is_changed: false,
            time: 0.0,
            // Another clip of the same object is shown in the same way.
            is_previewing: old
                .as_ref()
                .is_some_and(|old| old.root == root && old.is_previewing),
            is_recording: false,
            used_at: Instant::now(),
            shown: None,
            clip,
        });
    }

    /// Opens a clip on an object that plays it, preferably the one that is open already.
    /// Returns this object.
    pub fn open_clip(&mut self, reference: ClipReference) -> Option<ObjectId> {
        let open = self.animation.as_ref();
        let current = open.and_then(|session| session.root);
        let current = current.filter(|root| self.clips_of(*root).contains(&reference));
        let root = current.or_else(|| self.object_with_clip(reference));
        self.open_animation(root, reference);
        root
    }

    /// The first object whose Animator can play a clip.
    fn object_with_clip(&self, clip: ClipReference) -> Option<ObjectId> {
        // Many objects can have the same controller.
        let mut others = HashSet::new();
        self.scene.descendants(None).into_iter().find(|id| {
            let Some(animator) = self.scene.component::<Animator>(*id) else {
                return false;
            };
            let controller = animator.controller.0;
            if others.contains(&controller) {
                return false;
            }
            let is_used = self.clips_of(*id).contains(&clip);
            if !is_used {
                others.insert(controller);
            }
            is_used
        })
    }

    /// Writes changes and shows the objects as they are in the scene.
    pub fn close_animation(&mut self) -> Option<AnimationSession> {
        self.hide_animation();
        self.save_animation();
        self.animation.take()
    }

    /// Gives the objects the values of the clip until [`hide_animation`](
    /// Self::hide_animation). Call before windows draw the scene.
    pub(crate) fn show_animation(&mut self) {
        self.reload_animation();
        let is_stopped = self.state == PlayState::Stopped;
        let Some(session) = &mut self.animation else {
            return;
        };
        if session.used_at.elapsed() > TIMEOUT || !is_stopped {
            session.is_previewing = false;
            session.is_recording = false;
        }
        let entity = session.root.and_then(|root| self.scene.entity(root));
        let Some((root, entity)) = session
            .root
            .zip(entity)
            .filter(|_| session.is_previewing && session.shown.is_none())
        else {
            return;
        };
        let revision_before = self.scene.revision();
        let mut preview = ClipPreview::new(&self.scene, entity, session.clip.clone());
        preview.show(&mut self.scene, session.time);
        session.shown = Some(Shown {
            preview,
            capture: Capture::new(&self.scene, root),
            revision_before,
            revision_after: self.scene.revision(),
        });
    }

    /// Gives the objects their own values again, and records what the user has changed.
    pub(crate) fn hide_animation(&mut self) {
        let Some(mut session) = self.animation.as_mut() else {
            return;
        };
        let Some(shown) = session.shown.take() else {
            return;
        };
        let is_untouched = self.scene.revision() == shown.revision_after;
        let changes = if is_untouched {
            Vec::new()
        } else {
            shown.capture.changes(&self.scene)
        };
        let clip = &session.clip.clip;
        let target = |change: &CapturedChange| {
            let path = path_below(&self.scene, session.root?, change.object)?;
            Some(Property::new(&path, &change.component, &change.field.path))
        };
        let changes: Vec<_> = changes
            .into_iter()
            .filter_map(|change| Some((target(&change)?, change)))
            .collect();
        let is_animated = |target: &Property| {
            clip.curves.iter().any(|track| track.target == *target)
                || clip.values.iter().any(|track| track.target == *target)
        };
        let is_animated: Vec<bool> = changes
            .iter()
            .map(|(target, _)| is_animated(target))
            .collect();

        let can_record = session.is_recording && session.path.is_some();
        shown.preview.restore(&mut self.scene);
        for ((target, change), is_animated) in changes.into_iter().zip(is_animated) {
            if can_record {
                session.record(&target, &change.field.kind, &change.old, &change.new);
                if !is_animated {
                    self.restore_value(&change);
                }
            } else if is_animated {
                // Otherwise the change of the user would be lost at once.
                let (component, path) = (&change.component, &change.field.path);
                self.scene
                    .set_animated_value(change.object, component, path, &change.new);
                if let Some(session) = &mut self.animation {
                    session.is_previewing = false;
                }
            }
            // The borrow of the session ends with every change of the scene.
            let Some(current) = &mut self.animation else {
                return;
            };
            session = current;
        }
        if is_untouched && self.recorded_revision == shown.revision_before {
            // Nothing has changed, so nothing has to be compared.
            self.recorded_revision = self.scene.revision();
        }
    }

    /// Gives an object the value back that it had before it was recorded.
    fn restore_value(&mut self, change: &CapturedChange) {
        let Some(class) = change.component.strip_prefix(SCRIPT_PREFIX) else {
            let (component, path) = (&change.component, &change.field.path);
            self.scene
                .set_animated_value(change.object, component, path, &change.old);
            return;
        };
        let (field, part) = match change.field.path.split_once('.') {
            Some((field, part)) => (field, Some(part)),
            None => (change.field.path.as_str(), None),
        };
        self.scene.edit_script(change.object, class, |script| {
            let Some(value) = script.values.get_mut(field) else {
                return;
            };
            let target = match part {
                None => Some(value),
                Some(part) if value.is_array() => {
                    let index = ["x", "y", "z"].iter().position(|axis| *axis == part);
                    index.and_then(|index| value.get_mut(index))
                }
                Some(part) => value.get_mut(part),
            };
            if let Some(target) = target {
                *target = match &change.old {
                    FieldValue::Number(old) if target.is_boolean() => (*old >= 0.5).into(),
                    FieldValue::Number(old) if target.is_i64() || target.is_u64() => {
                        (old.round() as i64).into()
                    }
                    FieldValue::Number(old) => (*old).into(),
                    FieldValue::Other(old) => old.clone(),
                };
            }
        });
    }

    /// Writes the clip if it was changed.
    pub(crate) fn save_animation(&mut self) {
        let Some(session) = self.animation.as_mut().filter(|session| session.is_changed) else {
            return;
        };
        session.is_changed = false;
        let (Some(path), clip) = (session.path.clone(), session.clip.clone()) else {
            return;
        };
        if let Err(error) = self.write_file(&path, &clip.clip) {
            log::error!("could not save the clip: {error}");
        }
        let version = self.assets().clip_at(&path).map(|clip| clip.version);
        if let (Some(session), Some(version)) = (&mut self.animation, version) {
            session.version = version;
        }
    }

    /// Uses the file again after it was changed by Undo or another program.
    fn reload_animation(&mut self) {
        let Some(session) = &self.animation else {
            return;
        };
        let current = self.assets().clip(session.reference).cloned();
        let root_exists = session.root.is_none_or(|root| self.scene.contains(root));
        match current {
            Some(clip) if root_exists => {
                if let Some(session) = &mut self.animation
                    && session.version != clip.version
                    && !session.is_changed
                {
                    session.version = clip.version;
                    session.path.clone_from(&clip.path);
                    session.curves = curves_of(&clip.clip);
                    session.clip = clip;
                }
            }
            _ => {
                self.animation = None;
            }
        }
    }
}

/// Making new animations.
impl SceneEditor {
    /// The object with the Animator that animates an object: itself or one above it.
    pub fn animator_of(&self, id: ObjectId) -> Option<ObjectId> {
        let mut current = Some(id);
        while let Some(id) = current {
            if self.scene.has_component(id, ANIMATOR) {
                return Some(id);
            }
            current = self.scene.parent(id);
        }
        None
    }

    /// The clips that the Animator of an object can play.
    pub fn clips_of(&self, root: ObjectId) -> Vec<ClipReference> {
        let animator = self.scene.component::<Animator>(root);
        let controller = animator.and_then(|a| self.assets().controller(a.controller.0));
        controller.map_or_else(Vec::new, |controller| controller.data.clips())
    }

    /// Writes a new clip, and lets the object play it. It gets an Animator and a controller
    /// if it has none.
    pub fn create_clip(
        &mut self,
        root: ObjectId,
        name: &str,
        clip: &AnimationClip,
    ) -> Result<ClipReference, ProjectError> {
        let clip = self.create_clip_file(name, clip)?;
        if !clip.is_none() {
            self.add_clip(root, clip)?;
        }
        Ok(clip)
    }

    /// Writes a new clip that no object uses yet.
    pub fn create_clip_file(
        &mut self,
        name: &str,
        clip: &AnimationClip,
    ) -> Result<ClipReference, ProjectError> {
        let Some(folder) = self.animations_folder() else {
            log::warn!("create or open a project in the File menu to make animations");
            return Ok(ClipReference::default());
        };
        let name = file_name(name, "Animation");
        let path = unused_path(&folder, &name, Some(CLIP_EXTENSION));
        let asset = self.write_file(&path, clip)?;
        Ok(ClipReference { asset, clip: 0 })
    }

    /// Makes a file from a clip in a model, because models cannot be changed, and selects it.
    /// The Animator that the clip is open on plays the file from now on.
    pub fn copy_model_clip(&mut self, clip: ClipReference) -> Result<(), ProjectError> {
        let root = self.open_clip(clip);
        let Some(session) = &self.animation else {
            return Ok(());
        };
        let (name, curves) = (session.name().to_owned(), session.clip().clone());
        let copy = self.create_clip_file(&name, &curves)?;
        let Some(path) = self.assets().clip(copy).and_then(|copy| copy.path.clone()) else {
            return Ok(());
        };
        let animator = root.and_then(|root| self.scene.component::<Animator>(root));
        let controller = animator.and_then(|a| self.assets().controller(a.controller.0));
        if let Some(controller) = controller.cloned() {
            let mut data = controller.data.clone();
            data.replace_clip(clip, copy);
            self.write_file(&controller.path, &data)?;
        }
        self.select_asset(Some(path));
        self.open_animation(root, copy);
        Ok(())
    }

    fn animations_folder(&self) -> Option<PathBuf> {
        self.assets().root().map(|root| root.join("Animations"))
    }

    /// Adds a state with a clip to the controller of an object, which is made if there is
    /// none. Does nothing if it has the clip already.
    pub fn add_clip(&mut self, root: ObjectId, clip: ClipReference) -> Result<(), ProjectError> {
        let Some(name) = self.assets().clip(clip).map(|clip| clip.name.clone()) else {
            return Ok(());
        };
        if !self.scene.has_component(root, ANIMATOR) {
            self.scene.add_component(root, ANIMATOR);
        }
        let animator = self.scene.component::<Animator>(root).copied();
        let controller = animator.and_then(|a| self.assets().controller(a.controller.0));
        if let Some(controller) = controller.cloned() {
            let mut data = controller.data.clone();
            if data.clips().contains(&clip) {
                return Ok(());
            }
            if let Some(layer) = data.layers.first_mut() {
                let below = layer.states.iter().map(|state| state.position[1]);
                let y = below.fold(0.0, f32::max) + 60.0;
                layer.add_state(&name, Motion::Clip(clip), [260.0, y]);
            }
            self.write_file(&controller.path, &data)?;
            return Ok(());
        }
        let Some(folder) = self.animations_folder() else {
            return Ok(());
        };
        let object = self.scene.object(root).map(|object| object.name.clone());
        let file = file_name(&object.unwrap_or_default(), "Animator");
        let path = unused_path(&folder, &file, Some(CONTROLLER_EXTENSION));
        let id = self.write_file(&path, &ControllerData::with_clip(&name, clip))?;
        self.scene.edit_component(root, |animator: &mut Animator| {
            animator.controller = ControllerReference(id);
        });
        Ok(())
    }

    /// Creates an object that shows sprites one after another, and selects it.
    pub fn create_sprite_animation(
        &mut self,
        name: &str,
        sprites: &[SpriteReference],
    ) -> Result<Option<ObjectId>, ProjectError> {
        let Some(first) = sprites.first().copied() else {
            return Ok(None);
        };
        let mut clip = AnimationClip {
            frame_rate: SPRITE_FRAME_RATE,
            loop_time: true,
            ..Default::default()
        };
        let target = Property::new("", SPRITE_RENDERER, "sprite");
        let track = clip.value_track_mut(&target);
        for (index, sprite) in sprites.iter().enumerate() {
            track.set(index as f32 / SPRITE_FRAME_RATE, sprite_value(*sprite));
        }
        let id = self.scene.create(name, None);
        self.add_component(id, SPRITE_RENDERER);
        self.scene
            .edit_component(id, |renderer: &mut SpriteRenderer| {
                renderer.sprite = first;
            });
        self.create_clip(id, name, &clip)?;
        self.select(Some(id));
        Ok(Some(id))
    }
}

/// The curves of a clip that has tracks for bones instead, as those of models do.
fn curves_of(clip: &AnimationClip) -> Option<AnimationClip> {
    (!clip.bones.is_empty()).then(|| {
        clip.with_curves(|rotation| {
            let mut transform = Transform::default();
            transform.set_quaternion(rotation);
            transform.rotation
        })
    })
}

const SPRITE_RENDERER: &str = "engine.sprite_renderer";

/// A sprite as the value of a key.
pub fn sprite_value(sprite: SpriteReference) -> Value {
    json!({"texture": sprite.texture, "sprite": sprite.sprite})
}
