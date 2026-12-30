//! The time line, and the keys below it.

use std::{collections::HashSet, time::Instant};

use egui::{
    Align2, Color32, CursorIcon, FontId, PointerButton, Pos2, Rect, Response, Sense, Shape, Stroke,
    Ui, pos2, vec2,
};
use engine_editor::{
    AnimationSession,
    engine_assets::{
        AssetLibrary,
        animation::{AnimationClip, Property, SPRITE_FRAME_RATE, Tangents},
    },
    engine_scene::assets::SpriteReference,
    sprite_value,
    theme::{self, icons},
};

use super::{
    AnimationWindow, COLOR, ROW,
    keys::{self, KeyRef, Row},
};
use crate::{
    asset_fields::{DraggedGroup, released},
    thumbnails::paint_sprite,
};

/// Half of the size of a key.
const KEY: f32 = 5.0;

/// Which part of time is visible.
pub struct TimeView {
    /// The time at the left edge, in seconds.
    start: f32,
    /// Points per second.
    scale: f32,
    area: Rect,
    needs_fit: bool,
}

impl Default for TimeView {
    fn default() -> Self {
        Self {
            start: -0.05,
            scale: 200.0,
            area: Rect::NOTHING,
            needs_fit: true,
        }
    }
}

impl TimeView {
    /// Shows the whole clip in the next frame.
    pub fn fit_soon(&mut self) {
        self.needs_fit = true;
    }

    pub fn prepare(&mut self, area: Rect, clip: &AnimationClip) {
        self.area = area;
        if std::mem::take(&mut self.needs_fit) {
            let length = clip.length();
            let length = if length > 0.0 { length } else { 1.0 };
            self.scale = ((area.width() - 60.0) / length).clamp(5.0, 5000.0);
            self.start = -20.0 / self.scale;
        }
    }

    pub fn x(&self, time: f32) -> f32 {
        self.area.left() + (time - self.start) * self.scale
    }

    pub fn time(&self, x: f32) -> f32 {
        self.start + (x - self.area.left()) / self.scale
    }

    pub fn seconds(&self, points: f32) -> f32 {
        points / self.scale
    }

    /// The wheel changes the scale, and the middle or right button moves the view.
    pub fn navigate(&mut self, ui: &Ui, response: &Response) {
        if response.dragged_by(PointerButton::Middle) {
            self.start -= response.drag_delta().x / self.scale;
        }
        let Some(pointer) = response.hover_pos() else {
            return;
        };
        let (scroll, zoom) = ui.input(|input| (input.smooth_scroll_delta, input.zoom_delta()));
        if scroll.x != 0.0 {
            self.start -= scroll.x / self.scale;
        }
        let factor = (scroll.y * 0.003).exp() * zoom;
        if factor != 1.0 {
            let time = self.time(pointer.x);
            self.scale = (self.scale * factor).clamp(5.0, 20_000.0);
            self.start = time - (pointer.x - self.area.left()) / self.scale;
        }
    }

    /// The numbers and lines above the keys. Dragging there changes the time.
    pub fn ruler(
        &mut self,
        ui: &Ui,
        rect: Rect,
        session: &mut AnimationSession,
        playing: &mut Option<(Instant, f32)>,
    ) {
        let rate = session.clip().frame_rate.max(1.0);
        let response = ui.interact(rect, ui.id().with("ruler"), Sense::click_and_drag());
        self.navigate(ui, &response);
        if response.is_pointer_button_down_on()
            && !ui.input(|input| input.pointer.middle_down())
            && let Some(pointer) = response.interact_pointer_pos()
        {
            session.time = snapped(self.time(pointer.x), rate).max(0.0);
            session.is_previewing = true;
            *playing = None;
        }
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, theme::SECTION);
        let end = self.x(session.clip().length());
        let used = Rect::from_min_max(pos2(self.x(0.0), rect.top()), pos2(end, rect.bottom()));
        painter.rect_filled(used, 0.0, theme::DIVIDER.gamma_multiply(0.8));
        let step = self.frame_step(rate);
        for (frame, x) in self.lines(rate, step) {
            painter.vline(
                x,
                rect.bottom() - 6.0..=rect.bottom(),
                line(theme::TEXT_WEAK),
            );
            // As in other programs: seconds and frames.
            let whole = rate.round().max(1.0) as i64;
            let text = format!("{}:{:02}", frame / whole, frame % whole);
            painter.text(
                pos2(x + 3.0, rect.top() + 2.0),
                Align2::LEFT_TOP,
                text,
                FontId::proportional(10.0),
                theme::TEXT_WEAK,
            );
        }
    }

    /// How many frames are between two lines, so that numbers fit between them.
    fn frame_step(&self, rate: f32) -> i64 {
        let whole = rate.round().max(1.0) as i64;
        let steps = [1, 2, 5, 10, 15, 30];
        let small = steps.into_iter().filter(|step| *step < whole);
        let large = [1, 2, 5, 10, 30, 60, 300, 600].map(|seconds| seconds * whole);
        let mut steps = small.chain(large);
        let fits = |step: &i64| *step as f32 / rate * self.scale > 46.0;
        steps.find(fits).unwrap_or(600 * whole)
    }

    fn lines(&self, rate: f32, step: i64) -> impl Iterator<Item = (i64, f32)> {
        let first = (self.start * rate / step as f32).ceil().max(0.0) as i64;
        let last = (self.time(self.area.right()) * rate / step as f32).floor() as i64;
        (first..=last).map(move |index| {
            let frame = index * step;
            (frame, self.x(frame as f32 / rate))
        })
    }

    pub fn grid(&self, ui: &Ui, rect: Rect, clip: &AnimationClip) {
        let rate = clip.frame_rate.max(1.0);
        let painter = ui.painter_at(rect);
        let end = self.x(clip.length());
        let beyond = Rect::from_min_max(pos2(end.max(rect.left()), rect.top()), rect.max);
        painter.rect_filled(rect, 0.0, theme::WINDOW);
        painter.rect_filled(beyond, 0.0, theme::SIDEBAR);
        for (_, x) in self.lines(rate, self.frame_step(rate)) {
            painter.vline(x, rect.y_range(), line(theme::SECTION));
        }
    }

    /// The line at the current time.
    pub fn cursor(&self, ui: &Ui, area: Rect, time: f32, is_recording: bool) {
        let color = if is_recording {
            theme::ERROR
        } else {
            theme::TEXT_STRONG
        };
        let x = self.x(time);
        if area.x_range().contains(x) {
            ui.painter_at(area).vline(x, area.y_range(), line(color));
        }
    }
}

pub fn line(color: Color32) -> Stroke {
    Stroke::new(1.0, color)
}

/// The closest time at which there is a frame.
pub fn snapped(time: f32, rate: f32) -> f32 {
    (time * rate).round() / rate
}

/// What the user does with the mouse.
pub enum Drag {
    /// The clip and the selected keys as they were, and where the mouse was pressed.
    Keys(Box<AnimationClip>, Vec<KeyRef>, Pos2),
    /// A frame around keys, from this corner, and what was selected then.
    Frame(Pos2, Vec<KeyRef>),
    /// Changes the slope of a key: whether that after it, and not before.
    Slope(usize, usize, bool),
}

/// A key on the screen. Several can be at the same place in the row of a whole property.
struct Dot {
    center: Pos2,
    keys: Vec<KeyRef>,
}

impl AnimationWindow {
    /// The keys of all rows as points in time.
    pub(super) fn keys(
        &mut self,
        ui: &mut Ui,
        content: Rect,
        visible: Rect,
        rows: &[Row],
        session: &mut AnimationSession,
        assets: &AssetLibrary,
    ) {
        self.view.grid(ui, content, session.clip());
        let response = ui.interact(content, ui.id().with("keys"), Sense::click_and_drag());
        self.view.navigate(ui, &response);
        let dots = self.dots(content, visible, rows, session.clip());
        self.paint_dots(ui, content, rows, &dots, session.clip(), assets);
        self.drop_sprites(ui, &response, session);

        let pointer = response.interact_pointer_pos().or(response.hover_pos());
        let hit = pointer.and_then(|pointer| {
            let close = |dot: &&Dot| {
                let distance = (dot.center - pointer).abs();
                distance.x <= KEY + 2.0 && distance.y <= ROW / 2.0
            };
            dots.iter().rev().find(close).map(|dot| dot.keys.clone())
        });
        if hit.is_some() && self.drag.is_none() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        self.select(ui, &response, hit, session);
        if response.double_clicked()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let rate = session.clip().frame_rate.max(1.0);
            let time = snapped(self.view.time(pointer.x), rate).max(0.0);
            let row = ((pointer.y - content.top()) / ROW).floor() as usize;
            if let Some(row) = row.checked_sub(1).and_then(|row| rows.get(row)) {
                session.edit(|clip| keys::insert(clip, row, time));
            }
        }
        match &self.drag {
            Some(Drag::Keys(..)) => self.move_keys(ui, session, None),
            Some(Drag::Frame(start, before)) => {
                if let Some(pointer) = response.interact_pointer_pos() {
                    let frame = Rect::from_two_pos(*start, pointer);
                    let inside = dots.iter().filter(|dot| frame.contains(dot.center));
                    let mut selected = before.clone();
                    selected.extend(inside.flat_map(|dot| dot.keys.iter().copied()));
                    selected.sort();
                    selected.dedup();
                    self.selected = selected;
                    paint_frame(ui, visible, frame);
                }
            }
            _ => {}
        }
        if !ui.input(|input| input.pointer.any_down()) {
            self.drag = None;
        }
        self.key_menu(&response, session);
        self.event_details(ui, visible, session);
    }

    /// Selecting, and starting to drag, which are the same for keys and curves.
    pub(super) fn select(
        &mut self,
        ui: &Ui,
        response: &Response,
        hit: Option<Vec<KeyRef>>,
        session: &AnimationSession,
    ) {
        let keep = ui.input(|input| input.modifiers.command || input.modifiers.shift);
        let is_selected =
            |hit: &[KeyRef], selected: &[KeyRef]| hit.iter().all(|key| selected.contains(key));
        let is_primary = response.drag_started_by(PointerButton::Primary);
        if (is_primary || response.secondary_clicked())
            && let Some(hit) = &hit
            && !is_selected(hit, &self.selected)
        {
            if !keep {
                self.selected.clear();
            }
            self.selected.extend(hit);
        }
        if is_primary {
            let start = ui
                .input(|input| input.pointer.press_origin())
                .unwrap_or_default();
            self.drag = Some(if hit.is_some() {
                let clip = Box::new(session.clip().clone());
                Drag::Keys(clip, self.selected.clone(), start)
            } else {
                let before = if keep {
                    self.selected.clone()
                } else {
                    Vec::new()
                };
                Drag::Frame(start, before)
            });
        }
        if response.clicked() {
            match hit {
                Some(hit) if keep && is_selected(&hit, &self.selected) => {
                    self.selected.retain(|key| !hit.contains(key));
                }
                Some(hit) => {
                    if !keep {
                        self.selected.clear();
                    }
                    self.selected.extend(hit);
                }
                None if !keep => self.selected.clear(),
                None => {}
            }
        }
    }

    /// Moves the dragged keys. `value_scale` is the value per point, for curves.
    pub(super) fn move_keys(
        &mut self,
        ui: &Ui,
        session: &mut AnimationSession,
        value_scale: Option<f32>,
    ) {
        let Some(Drag::Keys(original, dragged, start)) = &self.drag else {
            return;
        };
        let Some(pointer) = ui.input(|input| input.pointer.latest_pos()) else {
            return;
        };
        let rate = original.frame_rate.max(1.0);
        let distance = pointer - *start;
        let mut time = snapped(self.view.seconds(distance.x), rate);
        let times = dragged
            .iter()
            .filter_map(|key| keys::time_of(original, *key));
        let first = times.fold(f32::INFINITY, f32::min);
        // All of them stop when the first one is at the start.
        time = time.max(-first);
        let value = value_scale.map_or(0.0, |scale| -distance.y * scale);
        let mut clip = (**original).clone();
        let moved = keys::shift(&mut clip, dragged, time, value);
        session.edit(|old| *old = clip);
        if session.is_editable() {
            self.selected = moved;
        }
    }

    fn dots(&self, content: Rect, visible: Rect, rows: &[Row], clip: &AnimationClip) -> Vec<Dot> {
        let mut dots = Vec::new();
        for (index, event) in clip.events.iter().enumerate() {
            dots.push(Dot {
                center: pos2(self.view.x(event.time), content.top() + ROW / 2.0),
                keys: vec![KeyRef::Event(index)],
            });
        }
        for (index, row) in rows.iter().enumerate() {
            let y = content.top() + (index as f32 + 1.5) * ROW;
            // Clips of models have hundreds of rows.
            if !visible.y_range().expand(ROW).contains(y) {
                continue;
            }
            let mut keys = keys::keys_of_row(clip, row);
            let time = |key: &KeyRef| keys::time_of(clip, *key).unwrap_or(0.0);
            keys.sort_by(|a, b| time(a).total_cmp(&time(b)));
            let first = dots.len();
            for key in keys {
                let x = self.view.x(time(&key));
                match dots[first..].last_mut() {
                    Some(dot) if (dot.center.x - x).abs() < 0.1 => dot.keys.push(key),
                    _ => dots.push(Dot {
                        center: pos2(x, y),
                        keys: vec![key],
                    }),
                }
            }
        }
        // Models can have thousands of keys that are not visible.
        dots.retain(|dot| content.x_range().expand(20.0).contains(dot.center.x));
        dots
    }

    fn paint_dots(
        &self,
        ui: &Ui,
        content: Rect,
        rows: &[Row],
        dots: &[Dot],
        clip: &AnimationClip,
        assets: &AssetLibrary,
    ) {
        let painter = ui.painter_at(content);
        for index in 0..=rows.len() {
            let y = content.top() + (index as f32 + 1.0) * ROW;
            painter.hline(content.x_range(), y, line(theme::SIDEBAR));
        }
        let selected: HashSet<&KeyRef> = self.selected.iter().collect();
        for dot in dots {
            if !ui.clip_rect().expand(10.0).contains(dot.center) {
                continue;
            }
            let is_selected = dot.keys.iter().any(|key| selected.contains(key));
            let color = if is_selected {
                theme::ACCENT
            } else {
                theme::TEXT
            };
            if let [KeyRef::Event(_)] = dot.keys.as_slice() {
                let center = dot.center;
                let flag = Rect::from_min_max(center + vec2(-1.0, -7.0), center + vec2(7.0, 2.0));
                painter.rect_filled(flag, 1.0, color);
                painter.vline(
                    center.x,
                    center.y - 7.0..=center.y + 8.0,
                    Stroke::new(1.5, color),
                );
                continue;
            }
            if let [KeyRef::Value(track, key)] = dot.keys.as_slice()
                && let Some(key) = clip.values[*track].keys.get(*key)
                && let Some(texture) = key.value["texture"].as_u64()
                && let Some(texture) = assets.texture(texture)
                && let Some(sprite) = key.value["sprite"].as_u64()
                && let Some(sprite) = texture.sprite(sprite as u32)
            {
                let rect = Rect::from_center_size(
                    dot.center + vec2(14.0, 0.0),
                    vec2(ROW - 4.0, ROW - 4.0),
                );
                paint_sprite(&painter, rect, texture, &sprite);
            }
            painter.add(diamond(dot.center, color));
        }
    }

    pub(super) fn key_menu(&mut self, response: &Response, session: &mut AnimationSession) {
        let is_editable = session.is_editable();
        response.context_menu(|ui| {
            theme::style_menu(ui);
            ui.add_enabled_ui(is_editable, |ui| {
                if theme::menu_entry(ui, icons::ADD_KEY, theme::TEXT, "Add Keys Here").clicked() {
                    self.add_keys(session);
                    ui.close();
                }
                let title = "Add Event Here";
                if theme::menu_entry(ui, icons::ADD_EVENT, theme::TEXT, title).clicked() {
                    self.add_event(session);
                    ui.close();
                }
            });
            ui.add_enabled_ui(is_editable && !self.selected.is_empty(), |ui| {
                if theme::menu_entry(ui, icons::TRASH, theme::TEXT, "Delete Keys").clicked() {
                    self.delete_keys(session);
                    ui.close();
                }
                ui.separator();
                self.tangent_items(ui, session);
            });
        });
    }

    /// How curves go through the selected keys.
    fn tangent_items(&mut self, ui: &mut Ui, session: &mut AnimationSession) {
        let current = self.selected.iter().find_map(|key| match key {
            KeyRef::Curve(track, key) => {
                let keys = session.clip().curves.get(*track)?.curve.keys();
                Some(keys.get(*key)?.tangents)
            }
            _ => None,
        });
        for (tangents, title) in [
            (Tangents::Auto, "Smooth"),
            (Tangents::Free, "Free Smooth"),
            (Tangents::Flat, "Flat"),
            (Tangents::Broken, "Broken"),
            (Tangents::Linear, "Linear"),
            (Tangents::Constant, "Constant"),
        ] {
            if theme::menu_item(ui, title, current == Some(tangents)).clicked() {
                let selected = self.selected.clone();
                session.edit(|clip| {
                    for key in selected {
                        if let KeyRef::Curve(track, key) = key {
                            clip.curves[track]
                                .curve
                                .edit(|keys| keys[key].tangents = tangents);
                        }
                    }
                });
                ui.close();
            }
        }
    }

    /// Sprites that are dropped on the time line are shown one after another.
    fn drop_sprites(&mut self, ui: &Ui, response: &Response, session: &mut AnimationSession) {
        if response.dnd_hover_payload::<SpriteReference>().is_some() {
            let stroke = Stroke::new(1.5, theme::SELECTION_OUTLINE);
            let kind = egui::StrokeKind::Inside;
            ui.painter().rect_stroke(response.rect, 0.0, stroke, kind);
        }
        let Some(first) = released::<SpriteReference>(response) else {
            return;
        };
        let sprites = DraggedGroup::with(ui, first, |group| &group.sprites);
        let Some(pointer) = ui.input(|input| input.pointer.latest_pos()) else {
            return;
        };
        let time = self.view.time(pointer.x);
        session.edit(|clip| {
            let mut tracks = clip.values.iter();
            let existing = tracks.find(|track| track.target.property == "sprite");
            let target = existing.map_or_else(
                || Property::new("", "engine.sprite_renderer", "sprite"),
                |track| track.target.clone(),
            );
            let mut time = time;
            if clip.is_empty() {
                clip.frame_rate = SPRITE_FRAME_RATE;
                clip.loop_time = true;
                time = 0.0;
            }
            let rate = clip.frame_rate.max(1.0);
            let start = snapped(time, rate).max(0.0);
            // At most as fast as usual for sprites, whatever the frame rate is.
            let step = (rate / SPRITE_FRAME_RATE).round().max(1.0) / rate;
            let track = clip.value_track_mut(&target);
            for (index, sprite) in sprites.iter().enumerate() {
                track.set(start + index as f32 * step, sprite_value(*sprite));
            }
        });
        session.is_previewing = true;
        self.view.fit_soon();
    }

    /// What the only selected event calls.
    fn event_details(&mut self, ui: &mut Ui, visible: Rect, session: &mut AnimationSession) {
        let [KeyRef::Event(index)] = self.selected[..] else {
            return;
        };
        let Some(mut event) = session.clip().events.get(index).cloned() else {
            return;
        };
        let size = vec2(280.0, 150.0);
        let min = pos2(
            (self.view.x(event.time) + 12.0).clamp(visible.left(), visible.right() - size.x),
            visible.top() + ROW + 4.0,
        );
        let shown = egui::Area::new(ui.id().with("event"))
            .fixed_pos(min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(size.x);
                    ui.add_enabled_ui(session.is_editable(), |ui| {
                        ui.label(theme::title("Animation Event"));
                        crate::reflect_ui::text_row(ui, "Function", &mut event.function, false);
                        let number = &mut event.number;
                        crate::reflect_ui::number_row(ui, "Float", number, None, 0.05, false);
                        let integer = &mut event.integer;
                        crate::reflect_ui::number_row(ui, "Int", integer, None, 0.1, false);
                        crate::reflect_ui::text_row(ui, "String", &mut event.text, false);
                    });
                    ui.weak("Calls this method of the scripts on the object with the Animator.");
                });
            });
        session.edit(|clip| clip.events[index] = event);
        // Clicks on the row with events choose others.
        let pointer = ui.input(|input| input.pointer.interact_pos());
        let is_on_events = pointer
            .is_some_and(|pointer| visible.contains(pointer) && pointer.y < visible.top() + ROW);
        if shown.response.clicked_elsewhere() && !is_on_events {
            self.selected.clear();
        }
    }
}

pub fn diamond(center: Pos2, color: Color32) -> Shape {
    let points = [(0.0, -KEY), (KEY, 0.0), (0.0, KEY), (-KEY, 0.0)];
    let points = points.map(|(x, y)| center + vec2(x, y));
    Shape::convex_polygon(points.to_vec(), color, Stroke::new(1.0, theme::BORDER))
}

/// The frame that the user draws around keys.
pub fn paint_frame(ui: &Ui, clip: Rect, frame: Rect) {
    ui.painter_at(clip).rect(
        frame,
        0.0,
        COLOR.gamma_multiply(0.12),
        line(COLOR),
        egui::StrokeKind::Inside,
    );
}
