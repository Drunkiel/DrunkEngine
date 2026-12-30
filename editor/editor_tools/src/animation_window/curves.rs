//! The curves of a clip, whose keys can be moved in time and value.

use egui::{Align2, FontId, PointerButton, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use engine_editor::{
    AnimationSession,
    engine_assets::animation::{Keyframe, Tangents},
    theme,
};

use super::{
    AnimationWindow,
    keys::{KeyRef, Row, part_color},
    timeline::{Drag, line, paint_frame},
};

/// The length of the handles that change the slope of a key.
const HANDLE: f32 = 46.0;

/// Which values are visible.
pub struct CurveView {
    /// The value in the middle.
    center: f32,
    /// Values per point.
    scale: f32,
    needs_fit: bool,
}

impl Default for CurveView {
    fn default() -> Self {
        Self {
            center: 0.0,
            scale: 0.02,
            needs_fit: true,
        }
    }
}

impl CurveView {
    /// Shows all values in the next frame.
    pub fn fit_soon(&mut self) {
        self.needs_fit = true;
    }

    fn y(&self, area: Rect, value: f32) -> f32 {
        area.center().y - (value - self.center) / self.scale
    }

    fn value(&self, area: Rect, y: f32) -> f32 {
        self.center + (area.center().y - y) * self.scale
    }
}

impl AnimationWindow {
    pub(super) fn curves(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        rows: &[Row],
        session: &mut AnimationSession,
    ) {
        let tracks = self.visible_curves(rows);
        self.fit(area, &tracks, session);
        self.view.grid(ui, area, session.clip());
        let response = ui.interact(area, ui.id().with("curves"), Sense::click_and_drag());
        let with_shift = ui.input(|input| input.modifiers.shift);
        if with_shift && response.hovered() {
            // Only the values.
            let scroll = ui.input(|i| i.smooth_scroll_delta.x + i.smooth_scroll_delta.y);
            if let Some(pointer) = response.hover_pos()
                && scroll != 0.0
            {
                let value = self.curve_view.value(area, pointer.y);
                self.curve_view.scale *= (-scroll * 0.003).exp();
                let new = self.curve_view.value(area, pointer.y);
                self.curve_view.center += value - new;
            }
        } else {
            self.view.navigate(ui, &response);
        }
        if response.dragged_by(PointerButton::Middle) {
            self.curve_view.center += response.drag_delta().y * self.curve_view.scale;
        }
        if response.hovered() && ui.input(|input| input.key_pressed(egui::Key::F)) {
            self.view.fit_soon();
            self.curve_view.fit_soon();
        }
        self.value_lines(ui, area);

        let mut points: Vec<(Pos2, KeyRef)> = Vec::new();
        let mut handles: Vec<(Pos2, usize, usize, bool)> = Vec::new();
        let painter = ui.painter_at(area);
        for track in &tracks {
            let Some(data) = session.clip().curves.get(*track) else {
                continue;
            };
            let part = data.target.split().1.unwrap_or("");
            let color = part_color(part);
            let step = 3.0;
            let count = (area.width() / step) as usize + 1;
            let line_points = (0..=count).map(|index| {
                let x = area.left() + index as f32 * step;
                let value = data.curve.at(self.view.time(x));
                pos2(x, self.curve_view.y(area, value))
            });
            painter.add(Shape::line(line_points.collect(), Stroke::new(1.5, color)));
            for (index, key) in data.curve.keys().iter().enumerate() {
                let center = pos2(self.view.x(key.time), self.curve_view.y(area, key.value));
                let reference = KeyRef::Curve(*track, index);
                let is_selected = self.selected.contains(&reference);
                if is_selected && matches!(key.tangents, Tangents::Free | Tangents::Broken) {
                    for is_after in [false, true] {
                        let handle = self.handle(center, key, is_after);
                        painter.line_segment([center, handle], line(theme::TEXT_WEAK));
                        painter.circle_filled(handle, 3.5, theme::TEXT_STRONG);
                        handles.push((handle, *track, index, is_after));
                    }
                }
                let fill = if is_selected {
                    theme::TEXT_STRONG
                } else {
                    color
                };
                painter.circle(center, 4.0, fill, line(theme::BORDER));
                points.push((center, reference));
            }
        }
        if tracks.is_empty() {
            let text = "Select a property on the left to see its curve.";
            let font = FontId::proportional(12.0);
            painter.text(
                area.center(),
                Align2::CENTER_CENTER,
                text,
                font,
                theme::TEXT_WEAK,
            );
        }

        let pressed = ui.input(|input| input.pointer.press_origin());
        let pointer = response.interact_pointer_pos().or(response.hover_pos());
        let at = if response.drag_started() {
            pressed
        } else {
            pointer
        };
        let handle = at.and_then(|at| {
            let mut handles = handles.iter();
            handles.find(|(handle, ..)| handle.distance(at) < 7.0)
        });
        if let Some((_, track, key, is_after)) = handle
            && response.drag_started_by(PointerButton::Primary)
        {
            self.drag = Some(Drag::Slope(*track, *key, *is_after));
        } else {
            let hit = at.and_then(|at| {
                let close = |(point, _): &&(Pos2, KeyRef)| point.distance(at) < 7.0;
                points.iter().rev().find(close).map(|(_, key)| vec![*key])
            });
            self.select(ui, &response, hit, session);
        }
        if response.double_clicked()
            && let (Some(pointer), [track, ..]) = (pointer, tracks.as_slice())
        {
            self.add_key_at(area, pointer, *track, &tracks, session);
        }
        match &self.drag {
            Some(Drag::Keys(..)) => {
                let scale = self.curve_view.scale;
                self.move_keys(ui, session, Some(scale));
            }
            Some(Drag::Slope(track, key, is_after)) => {
                if let Some(pointer) = pointer {
                    self.change_slope(area, pointer, (*track, *key, *is_after), session);
                }
            }
            Some(Drag::Frame(start, before)) => {
                if let Some(pointer) = response.interact_pointer_pos() {
                    let frame = Rect::from_two_pos(*start, pointer);
                    let mut selected = before.clone();
                    let inside = points.iter().filter(|(point, _)| frame.contains(*point));
                    selected.extend(inside.map(|(_, key)| *key));
                    selected.sort();
                    selected.dedup();
                    self.selected = selected;
                    paint_frame(ui, area, frame);
                }
            }
            None => {}
        }
        if !ui.input(|input| input.pointer.any_down()) {
            self.drag = None;
        }
        self.key_menu(&response, session);
    }

    /// Those of the rows that the user has chosen, or all of them.
    fn visible_curves(&self, rows: &[Row]) -> Vec<usize> {
        let is_shown = |row: &&Row| self.shown_rows.is_empty() || self.shown_rows.contains(&row.id);
        let tracks = rows.iter().filter(is_shown).flat_map(|row| &row.tracks);
        let mut tracks: Vec<usize> = tracks
            .filter_map(|track| match track {
                KeyRef::Curve(track, _) => Some(*track),
                _ => None,
            })
            .collect();
        tracks.sort_unstable();
        tracks.dedup();
        tracks
    }

    fn fit(&mut self, area: Rect, tracks: &[usize], session: &AnimationSession) {
        if !std::mem::take(&mut self.curve_view.needs_fit) {
            return;
        }
        let curves = tracks
            .iter()
            .filter_map(|track| session.clip().curves.get(*track));
        let values = curves.flat_map(|track| track.curve.keys().iter().map(|key| key.value));
        let start = (f32::INFINITY, f32::NEG_INFINITY);
        let (min, max) = values.fold(start, |(min, max), v| (min.min(v), max.max(v)));
        if min > max {
            return;
        }
        let size = (max - min).max(min.abs().max(max.abs()) * 0.02).max(0.1);
        self.curve_view.center = (min + max) / 2.0;
        self.curve_view.scale = size / (area.height() - 50.0).max(40.0);
    }

    fn value_lines(&self, ui: &Ui, area: Rect) {
        let painter = ui.painter_at(area);
        let wanted = self.curve_view.scale * 40.0;
        let power = 10_f32.powf(wanted.log10().floor());
        let steps = [1.0, 2.0, 5.0, 10.0].map(|step| step * power);
        let step = steps
            .into_iter()
            .find(|step| *step >= wanted)
            .unwrap_or(wanted);
        let first = (self.curve_view.value(area, area.bottom()) / step).ceil() as i64;
        let last = (self.curve_view.value(area, area.top()) / step).floor() as i64;
        for index in first..=last.min(first + 200) {
            let value = index as f32 * step;
            let y = self.curve_view.y(area, value);
            let color = if index == 0 {
                theme::DIVIDER
            } else {
                theme::SECTION
            };
            painter.hline(area.x_range(), y, line(color));
            let digits = (-power.log10()).max(0.0) as usize;
            painter.text(
                pos2(area.left() + 4.0, y - 1.0),
                Align2::LEFT_BOTTOM,
                format!("{value:.digits$}"),
                FontId::proportional(10.0),
                theme::TEXT_WEAK,
            );
        }
    }

    /// Where the handle for the slope before or after a key is.
    fn handle(&self, center: Pos2, key: &Keyframe, is_after: bool) -> Pos2 {
        let slope = if is_after {
            key.slope_out
        } else {
            key.slope_in
        };
        // The slope on the screen.
        let direction =
            vec2(1.0, -slope * self.view.seconds(1.0) / self.curve_view.scale).normalized();
        center + direction * if is_after { HANDLE } else { -HANDLE }
    }

    fn change_slope(
        &self,
        area: Rect,
        pointer: Pos2,
        (track, index, is_after): (usize, usize, bool),
        session: &mut AnimationSession,
    ) {
        let Some(key) = session.clip().curves.get(track) else {
            return;
        };
        let Some(key) = key.curve.keys().get(index).copied() else {
            return;
        };
        let value = self.curve_view.value(area, pointer.y) - key.value;
        let time = self.view.time(pointer.x) - key.time;
        // Never to the other side of the key.
        let time = if is_after {
            time.max(1e-3)
        } else {
            time.min(-1e-3)
        };
        let slope = value / time;
        session.edit(|clip| {
            clip.curves[track].curve.edit(|keys| {
                let key = &mut keys[index];
                if key.tangents == Tangents::Free {
                    (key.slope_in, key.slope_out) = (slope, slope);
                } else if is_after {
                    key.slope_out = slope;
                } else {
                    key.slope_in = slope;
                }
            });
        });
    }

    /// Adds a key to the curve that is closest to the pointer.
    fn add_key_at(
        &mut self,
        area: Rect,
        pointer: Pos2,
        first: usize,
        tracks: &[usize],
        session: &mut AnimationSession,
    ) {
        let clip = session.clip();
        let time = self.view.time(pointer.x);
        let distance = |track: &usize| {
            let value = clip.curves[*track].curve.at(time);
            (self.curve_view.y(area, value) - pointer.y).abs()
        };
        let closest = tracks
            .iter()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)));
        let track = closest.copied().unwrap_or(first);
        let time = super::timeline::snapped(time, clip.frame_rate.max(1.0)).max(0.0);
        session.edit(|clip| {
            clip.curves[track].curve.insert_on_curve(time);
        });
    }
}
