//! The Animation window: the time line of a clip, its keys and curves.

mod curves;
mod keys;
mod properties;
mod timeline;

use std::time::{Duration, Instant};

use egui::{ComboBox, DragValue, Key, Modifiers, Rect, ScrollArea, Sense, Stroke, Ui, vec2};
use engine_editor::{
    AnimationSession, EditorContext, EditorWindow, PlayState, SceneEditor,
    engine_assets::animation::{AnimationClip, ClipEvent, ClipReference},
    engine_scene::{ObjectId, Scene},
    theme::{self, icons, kind},
};

use crate::{
    asset_fields::clip_name,
    renaming::{Renaming, RenamingResult},
};
use curves::CurveView;
use keys::{Clipboard, KeyRef, Row};
use properties::Contents;
use timeline::{Drag, TimeView};

/// The clip stays in the scene as long as the window asks for it.
const KEEP_ALIVE: Duration = Duration::from_millis(250);

/// The height of the rows with properties.
const ROW: f32 = 21.0;
/// The height of the time line above the rows.
const RULER: f32 = 24.0;
const NAMES_WIDTH: f32 = 290.0;

/// Edits the clips of the object that is selected, or of the one above it that has an
/// Animator.
#[derive(Default)]
pub struct AnimationWindow {
    view: TimeView,
    curve_view: CurveView,
    shows_curves: bool,
    selected: Vec<KeyRef>,
    drag: Option<Drag>,
    clipboard: Clipboard,
    /// Since when the clip is played, and at what time it started.
    playing: Option<(Instant, f32)>,
    collapsed: Vec<String>,
    /// Rows whose curves are shown. All of them if it is empty.
    shown_rows: Vec<String>,
    naming: Option<Renaming<()>>,
    /// The menu with properties is open.
    is_adding: bool,
    /// The clip that the selection belongs to.
    clip: Option<(Option<ObjectId>, ClipReference)>,
}

impl EditorWindow for AnimationWindow {
    fn toolbar(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        self.follow_selection(ctx.scene_mut());
        let is_stopped = ctx.scene().play_state() == PlayState::Stopped;
        let has_object = ctx
            .scene()
            .animation()
            .is_some_and(|session| session.root().is_some());
        let Some(session) = ctx.scene_mut().animation_mut() else {
            return;
        };
        ui.add_enabled_ui(is_stopped, |ui| {
            let is_previewing = session.is_previewing;
            let hint = "Preview: show the clip in the scene";
            ui.add_enabled_ui(has_object, |ui| {
                let is_shown = is_previewing && has_object;
                if theme::tool_button(ui, icons::CLIP, is_shown, hint).clicked() {
                    session.is_previewing = !is_previewing;
                    session.is_recording &= session.is_previewing;
                    self.playing = None;
                }
            });
            let hint = "Record: changes of the objects become keys";
            ui.add_enabled_ui(session.is_editable() && has_object, |ui| {
                let button = theme::tool_button(ui, icons::RECORD, session.is_recording, hint);
                if session.is_recording {
                    icons::RECORD.paint(ui.painter(), button.rect.shrink(4.0), theme::ERROR);
                }
                if button.clicked() {
                    session.is_recording = !session.is_recording;
                    session.is_previewing = true;
                    self.playing = None;
                }
            });
            theme::tool_separator(ui);
            self.transport(ui, session);
        });
        theme::tool_separator(ui);
        self.clip_menu(ui, ctx.scene_mut());
        theme::tool_separator(ui);
        let Some(session) = ctx.scene_mut().animation_mut() else {
            return;
        };
        let is_editable = session.is_editable();
        ui.add_enabled_ui(is_editable, |ui| {
            if theme::icon_button(ui, icons::ADD_KEY, "Add keys for the selected rows (K)")
                .clicked()
            {
                self.add_keys(session);
            }
            if theme::icon_button(ui, icons::ADD_EVENT, "Add an event at this time").clicked() {
                self.add_event(session);
            }
        });
        theme::tool_separator(ui);
        for (curves, icon, hint) in [(false, icons::KEY, "Keys"), (true, icons::CURVE, "Curves")] {
            let is_selected = self.shows_curves == curves;
            if theme::tool_button(ui, icon, is_selected, hint).clicked() {
                self.shows_curves = curves;
                self.curve_view.fit_soon();
            }
        }
        if !is_editable {
            ui.weak("Clips of models cannot be changed.");
            if let Some(clip) = ctx.scene().animation().map(|session| session.reference()) {
                copy_button(ui, ctx.scene_mut(), clip);
            }
        }
        if !has_object {
            ui.weak("No object in the scene plays this clip.");
        }
    }

    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        if ctx.scene().animation().is_none() {
            self.start(ui, ctx.scene_mut());
            return;
        }
        let is_focused = ctx.is_focused() && !ui.ctx().text_edit_focused();
        self.play(ui, ctx.scene_mut());
        self.time_line(ui, ctx, is_focused);
        if ctx
            .scene()
            .animation()
            .is_some_and(|session| session.is_previewing)
        {
            ui.ctx().request_repaint_after(KEEP_ALIVE);
        }
    }

    fn on_close(&mut self, ctx: &mut EditorContext<'_>) {
        ctx.scene_mut().close_animation();
    }
}

impl AnimationWindow {
    /// Opens the clip of another object once it is selected.
    fn follow_selection(&mut self, scene: &mut SceneEditor) {
        let open = scene
            .animation()
            .map(|session| (session.root(), session.reference()));
        // A clip that is selected in the Project window.
        let in_model = scene.selected_clip();
        let asset = in_model.or_else(|| {
            let path = scene.selected_asset()?;
            let assets = scene.assets();
            assets.clip_at(path)?;
            Some(ClipReference {
                asset: assets.id_at(path)?,
                clip: 0,
            })
        });
        if let Some(clip) = asset {
            // Only looks for an object if there is none yet.
            if !matches!(open, Some((Some(_), current)) if current == clip) {
                scene.open_clip(clip);
            }
        } else if let Some(id) = scene.selection() {
            let root = scene.animator_of(id);
            let clips = root.map_or_else(Vec::new, |root| scene.clips_of(root));
            let current = open.filter(|(old, _)| *old == root).map(|(_, clip)| clip);
            let wanted = current
                .filter(|clip| clips.contains(clip))
                .or(clips.first().copied());
            match wanted {
                Some(clip) => scene.open_animation(root, clip),
                None => {
                    scene.close_animation();
                }
            }
        }
        let open = scene
            .animation()
            .map(|session| (session.root(), session.reference()));
        if self.clip != open {
            self.clip = open;
            self.selected.clear();
            self.shown_rows.clear();
            self.drag = None;
            self.playing = None;
            self.view.fit_soon();
            self.curve_view.fit_soon();
        }
    }

    /// Shown while there is no clip.
    fn start(&mut self, ui: &mut Ui, scene: &mut SceneEditor) {
        let Some(id) = scene.selection() else {
            let text = "Select an object to animate it and everything below it.";
            theme::empty_state(ui, icons::CLIP, text);
            return;
        };
        let root = scene.animator_of(id).unwrap_or(id);
        let name = scene.scene().object(root).map(|object| object.name.clone());
        let name = name.unwrap_or_default();
        ui.add_space(ui.available_height() * 0.3);
        ui.vertical_centered(|ui| {
            ui.label(format!("To animate {name}, create a clip for it."));
            ui.add_space(theme::SPACE);
            let button = egui::Button::new("Create Clip");
            if ui.add_sized(vec2(140.0, 28.0), button).clicked() {
                create(scene, root, &format!("{name} Animation"));
            }
        });
    }

    fn transport(&mut self, ui: &mut Ui, session: &mut AnimationSession) {
        let clip = session.clip();
        let (rate, length) = (clip.frame_rate.max(1.0), clip.length());
        let now = session.time;
        let mut time = None;
        if theme::icon_button(ui, icons::TO_START, "Go to the start").clicked() {
            time = Some(0.0);
        }
        if theme::icon_button(ui, icons::CHEVRON_LEFT, "Go to the key before").clicked() {
            let times = keys::key_times(clip);
            let before = times.iter().rev().find(|time| **time < now - 1e-3);
            time = before.copied().or(Some(0.0));
        }
        let is_playing = self.playing.is_some();
        let icon = if is_playing {
            icons::PAUSE
        } else {
            icons::PLAY
        };
        if theme::tool_button(ui, icon, is_playing, "Play the clip").clicked() {
            self.playing = (!is_playing).then(|| {
                let start = if now >= length - 1e-3 { 0.0 } else { now };
                (Instant::now(), start)
            });
            session.is_previewing = true;
            session.is_recording = false;
        }
        if theme::icon_button(ui, icons::CHEVRON_RIGHT, "Go to the next key").clicked() {
            let times = keys::key_times(session.clip());
            time = times.iter().find(|time| **time > now + 1e-3).copied();
        }
        if theme::icon_button(ui, icons::TO_END, "Go to the end").clicked() {
            time = Some(length);
        }
        let mut frame = (now * rate).round() as i32;
        let field = DragValue::new(&mut frame).range(0..=100_000).speed(0.2);
        let field = theme::number_field(ui, field, 52.0);
        if field.on_hover_text("The current frame").changed() {
            time = Some(frame as f32 / rate);
        }
        if let Some(time) = time {
            session.time = time;
            session.is_previewing = true;
            self.playing = None;
        }
    }

    /// Advances the time while the clip is played.
    fn play(&mut self, ui: &Ui, scene: &mut SceneEditor) {
        let is_stopped = scene.play_state() == PlayState::Stopped;
        let Some(session) = scene.animation_mut() else {
            return;
        };
        if !is_stopped || !session.is_previewing {
            self.playing = None;
        }
        if let Some((start, from)) = self.playing {
            let length = session.clip().length().max(1e-3);
            // Always from the start again, so that the user can look at it.
            session.time = (from + start.elapsed().as_secs_f32()) % length;
            ui.ctx().request_repaint();
        }
    }

    fn clip_menu(&mut self, ui: &mut Ui, scene: &mut SceneEditor) {
        let Some(session) = scene.animation() else {
            return;
        };
        let (root, current, is_editable) =
            (session.root(), session.reference(), session.is_editable());
        if let Some(naming) = &mut self.naming {
            let (rect, _) = ui.allocate_exact_size(vec2(170.0, 20.0), Sense::hover());
            let result = naming.show(ui, rect);
            if !matches!(result, RenamingResult::Continue) {
                self.naming = None;
            }
            if let (RenamingResult::Rename(name), Some(root)) = (result, root) {
                create(scene, root, &name);
            }
            return;
        }
        let assets = scene.assets().clone();
        let name = |clip| clip_name(&assets, clip).unwrap_or_else(|| "Missing".to_owned());
        let mut chosen = None;
        let mut is_new = false;
        let clips = root.map_or_else(|| vec![current], |root| scene.clips_of(root));
        ComboBox::from_id_salt("clip")
            .selected_text(name(current))
            .width(170.0)
            .show_ui(ui, |ui| {
                for clip in clips {
                    if ui.selectable_label(clip == current, name(clip)).clicked() {
                        chosen = Some(clip);
                    }
                }
                if root.is_some() {
                    ui.separator();
                    is_new = ui.selectable_label(false, "Create New Clip").clicked();
                }
            });
        if let Some(clip) = chosen {
            // The selection of a file would open that one again.
            if !scene.selected_assets().is_empty() {
                scene.select(root);
            }
            scene.open_animation(root, clip);
        }
        if is_new {
            self.naming = Some(Renaming::new((), "New Animation".to_owned()));
        }
        let Some(session) = scene.animation_mut().filter(|_| is_editable) else {
            return;
        };
        theme::icon_form(ui, icons::SETTINGS, "Settings of the clip", |ui| {
            ui.set_width(230.0);
            let mut clip = session.clip().clone();
            theme::property(ui, "Frames Per Second", |ui| {
                let field = DragValue::new(&mut clip.frame_rate).range(1.0..=1000.0);
                theme::number_field(ui, field, 70.0);
            });
            theme::property(ui, "Loop Time", |ui| {
                theme::checkbox(ui, &mut clip.loop_time, "", false);
            });
            session.edit(|old| *old = clip);
        });
    }

    /// The names on the left, and the keys or curves on the right.
    fn time_line(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>, is_focused: bool) {
        let scene = ctx.scene_mut();
        let assets = scene.assets().clone();
        let root = scene.animation().and_then(|session| session.root());
        // Reading all values takes long, so only while they are needed.
        let contents = root
            .filter(|_| self.is_adding)
            .map_or_else(Default::default, |root| {
                let selected = scene.selection();
                let is_below = |id: &ObjectId| scene.scene().is_within(*id, root);
                Contents::new(scene, root, selected.filter(is_below).unwrap_or(root))
            });
        let mut chosen = None;
        let Some(session) = scene.animation_mut() else {
            return;
        };
        let rows = keys::rows(session.clip(), &self.collapsed);
        keys::remove_missing(&mut self.selected, session.clip());

        let area = ui.available_rect_before_wrap();
        let names_width = NAMES_WIDTH.min(area.width() * 0.5);
        let (names, times) = area.split_left_right_at_x(area.left() + names_width);
        let ruler = Rect::from_min_max(times.min, egui::pos2(times.right(), times.top() + RULER));
        self.view.prepare(times, session.clip());

        ui.painter().rect_filled(names, 0.0, theme::SIDEBAR);
        let events_name = Rect::from_min_size(names.min, vec2(names.width(), RULER));
        ui.painter().text(
            events_name.left_center() + vec2(8.0, 0.0),
            egui::Align2::LEFT_CENTER,
            session.name(),
            egui::FontId::proportional(12.0),
            theme::TEXT_WEAK,
        );

        self.view.ruler(ui, ruler, session, &mut self.playing);
        let below = Rect::from_min_max(egui::pos2(area.left(), ruler.bottom()), area.max);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(below));
        // Over the keys, the wheel changes the scale of the time line.
        let scrolls_rows = ui.input(|input| {
            let pointer = input.pointer.hover_pos();
            pointer.is_some_and(|pointer| pointer.x < names.right())
        });
        ScrollArea::vertical()
            .id_salt("animation_rows")
            .auto_shrink([false, false])
            .scroll_source(egui::scroll_area::ScrollSource {
                mouse_wheel: scrolls_rows,
                ..Default::default()
            })
            .show(&mut child, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let height = (rows.len() as f32 + 2.0) * ROW + 12.0;
                let size = vec2(below.width(), height.max(below.height()));
                let (content, _) = ui.allocate_exact_size(size, Sense::hover());
                let names = Rect::from_min_size(content.min, vec2(names_width, content.height()));
                let mut keys_area = content;
                keys_area.min.x = names.right();
                self.names(ui, names, &rows, session);
                let add = Rect::from_min_size(
                    names.min + vec2(10.0, (rows.len() as f32 + 1.0) * ROW + 6.0),
                    vec2(130.0, 24.0),
                );
                if session.is_editable() && root.is_some() {
                    (self.is_adding, chosen) = properties::add_button(ui, add, contents);
                }
                if self.shows_curves {
                    let visible = keys_area.intersect(below);
                    self.curves(ui, visible, &rows, session);
                } else {
                    self.keys(ui, keys_area, below, &rows, session, &assets);
                }
            });
        let stroke = Stroke::new(1.0, theme::BORDER);
        ui.painter().vline(names.right(), area.y_range(), stroke);
        self.view
            .cursor(ui, times, session.time, session.is_recording);
        if is_focused {
            self.shortcuts(ui, session);
        }
        if let Some(chosen) = chosen {
            properties::add(scene, chosen);
        }
    }

    fn shortcuts(&mut self, ui: &Ui, session: &mut AnimationSession) {
        let (copy, paste, delete, all, key) = ui.input_mut(|input| {
            let copied = |event: &egui::Event| matches!(event, egui::Event::Copy);
            let pasted = |event: &egui::Event| matches!(event, egui::Event::Paste(_));
            (
                input.events.iter().any(copied) || input.consume_key(Modifiers::COMMAND, Key::C),
                input.events.iter().any(pasted) || input.consume_key(Modifiers::COMMAND, Key::V),
                input.consume_key(Modifiers::NONE, Key::Delete),
                input.consume_key(Modifiers::COMMAND, Key::A),
                input.consume_key(Modifiers::NONE, Key::K),
            )
        });
        if copy && !self.selected.is_empty() {
            self.clipboard = Clipboard::new(session.clip(), &self.selected);
            // Otherwise pasting would not be noticed with an empty clipboard.
            ui.ctx().copy_text("animation keys".to_owned());
        }
        if paste {
            let time = session.time;
            let mut pasted = Vec::new();
            session.edit(|clip| pasted = self.clipboard.paste(clip, time));
            self.selected = pasted;
        }
        if delete {
            self.delete_keys(session);
        }
        if all {
            self.selected = keys::all_keys(session.clip());
        }
        if key {
            self.add_keys(session);
        }
    }

    fn delete_keys(&mut self, session: &mut AnimationSession) {
        let selected = std::mem::take(&mut self.selected);
        session.edit(|clip| keys::delete(clip, &selected));
    }

    /// Adds keys at the current time that do not change the clip.
    fn add_keys(&mut self, session: &mut AnimationSession) {
        let time = session.time;
        let shown = self.shown_rows.clone();
        session.edit(|clip| {
            for row in keys::rows(clip, &[]) {
                if shown.is_empty() || shown.contains(&row.id) {
                    keys::insert(clip, &row, time);
                }
            }
        });
    }

    fn add_event(&mut self, session: &mut AnimationSession) {
        let time = session.time;
        session.edit(|clip| {
            clip.events.push(ClipEvent {
                time,
                ..Default::default()
            });
            clip.events.sort_by(|a, b| a.time.total_cmp(&b.time));
        });
        let index = session.clip().events.iter().position(|e| e.time == time);
        self.selected = index.map(KeyRef::Event).into_iter().collect();
    }

    /// The names of the properties with their current values.
    fn names(&mut self, ui: &mut Ui, area: Rect, rows: &[Row], session: &mut AnimationSession) {
        let events = Rect::from_min_size(area.min, vec2(area.width(), ROW));
        let painter = ui.painter_at(area);
        icons::EVENT.paint(
            &painter,
            Rect::from_center_size(events.left_center() + vec2(16.0, 0.0), vec2(12.0, 12.0)),
            theme::TEXT_WEAK,
        );
        painter.text(
            events.left_center() + vec2(28.0, 0.0),
            egui::Align2::LEFT_CENTER,
            "Events",
            egui::FontId::proportional(12.0),
            theme::TEXT_WEAK,
        );
        let mut deleted = None;
        for (index, row) in rows.iter().enumerate() {
            let min = area.min + vec2(0.0, (index as f32 + 1.0) * ROW);
            let rect = Rect::from_min_size(min, vec2(area.width(), ROW));
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let id = ui.id().with(("row", &row.id));
            let response = ui.interact(rect, id, Sense::click());
            let is_selected = self.shown_rows.contains(&row.id);
            theme::row_background(ui, rect, is_selected, response.hovered());
            if row.has_parts {
                let arrow =
                    Rect::from_center_size(rect.left_center() + vec2(12.0, 0.0), vec2(12.0, 12.0));
                let is_open = !self.collapsed.contains(&row.id);
                if theme::fold_arrow(ui, arrow, id.with("arrow"), is_open) {
                    if is_open {
                        self.collapsed.push(row.id.clone());
                    } else {
                        self.collapsed.retain(|other| *other != row.id);
                    }
                }
            }
            let left = if row.is_part { 38.0 } else { 22.0 };
            let value_width = 74.0;
            let name = Rect::from_min_max(
                rect.min + vec2(left, 0.0),
                rect.max - vec2(value_width + 4.0, 0.0),
            );
            let color = row.color.unwrap_or(if is_selected {
                theme::TEXT_STRONG
            } else {
                theme::TEXT
            });
            ui.painter_at(name).text(
                name.left_center(),
                egui::Align2::LEFT_CENTER,
                &row.title,
                egui::FontId::proportional(12.0),
                color,
            );
            if response.clicked() {
                let keep = ui.input(|input| input.modifiers.command || input.modifiers.shift);
                if !keep {
                    self.shown_rows.clear();
                }
                if is_selected && keep {
                    self.shown_rows.retain(|other| *other != row.id);
                } else {
                    self.shown_rows.push(row.id.clone());
                }
                self.selected = keys::keys_of_row(session.clip(), row);
                self.curve_view.fit_soon();
            }
            response.context_menu(|ui| {
                theme::style_menu(ui);
                ui.add_enabled_ui(session.is_editable(), |ui| {
                    let title = "Remove Property";
                    if theme::menu_entry(ui, icons::TRASH, theme::TEXT, title).clicked() {
                        deleted = Some(row.clone());
                        ui.close();
                    }
                });
            });
            response.on_hover_text(&row.hint);
            if let [KeyRef::Curve(track, _)] = row.tracks.as_slice() {
                let value = Rect::from_min_max(
                    egui::pos2(rect.right() - value_width, rect.top() + 1.0),
                    rect.max - vec2(4.0, 1.0),
                );
                self.value_field(ui, value, *track, session);
            }
        }
        if let Some(row) = deleted {
            self.selected.clear();
            session.edit(|clip| keys::remove_row(clip, &row));
        }
    }

    /// The value of a curve at the current time. Changing it adds a key.
    fn value_field(&self, ui: &mut Ui, rect: Rect, track: usize, session: &mut AnimationSession) {
        let time = session.time;
        let Some(curve) = session.clip().curves.get(track).map(|track| &track.curve) else {
            return;
        };
        let mut value = curve.at(time);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        child.spacing_mut().interact_size.y = rect.height();
        let field = DragValue::new(&mut value).speed(0.02).max_decimals(3);
        let is_editable = session.is_editable();
        let changed = child
            .add_enabled_ui(is_editable, |ui| {
                theme::number_field(ui, field, rect.width()).changed()
            })
            .inner;
        if changed {
            session.edit(|clip| {
                clip.curves[track].curve.set(time, value);
            });
        }
    }
}

/// Makes a clip that can be changed from one in a model.
pub fn copy_button(ui: &mut Ui, scene: &mut SceneEditor, clip: ClipReference) -> bool {
    let hint = "Makes a file of this clip, and lets the Animator play the file instead";
    let is_clicked = ui.button("Edit a Copy").on_hover_text(hint).clicked();
    if is_clicked && let Err(error) = scene.copy_model_clip(clip) {
        log::error!("could not copy the clip: {error}");
    }
    is_clicked
}

/// Creates a clip for an object and opens it.
fn create(scene: &mut SceneEditor, root: ObjectId, name: &str) {
    match scene.create_clip(root, name, &AnimationClip::default()) {
        Ok(clip) if !clip.is_none() => {
            scene.open_animation(root, clip);
            if let Some(session) = scene.animation_mut() {
                session.is_previewing = true;
            }
        }
        Ok(_) => {}
        Err(error) => log::error!("could not create the clip: {error}"),
    }
}

/// The name of an object below another one, for the user.
fn object_name(scene: &Scene, id: ObjectId) -> String {
    scene
        .object(id)
        .map_or_else(String::new, |o| o.name.clone())
}

/// The color of the clip in time lines and graphs.
const COLOR: egui::Color32 = kind::ANIMATION;
