use std::time::{Duration, Instant};

use egui::{Color32, FontId, Rect, RichText, ScrollArea, Sense, Stroke, Ui, vec2};
use engine_core::{FrameRate, FrameRateSummary};
use engine_editor::{
    EditorContext, EditorWindow, PlayState, engine_project::sections::GraphicsSettings,
    engine_scene::meshes::renderer_of, theme,
};

/// Numbers that change more often cannot be read.
const REFRESH_INTERVAL: Duration = Duration::from_millis(250);

const GRAPH_HEIGHT: f32 = 90.0;
/// Width of one frame in the graph.
const BAR_WIDTH: f32 = 2.0;
/// Frames as long as this are always inside of the graph.
const MIN_GRAPH_TIME: Duration = Duration::from_millis(20);

const GOOD: Color32 = Color32::from_rgb(0x6c, 0xc0, 0x64);
const SLOW: Color32 = Color32::from_rgb(0xe0, 0xb0, 0x40);
const BAD: Color32 = Color32::from_rgb(0xe0, 0x5a, 0x48);

/// Shows how fast the game runs and how much there is to do in a frame.
#[derive(Default)]
pub struct FrameStatsWindow {
    shown: FrameRateSummary,
    objects: usize,
    meshes: usize,
    updated: Option<Instant>,
}

impl EditorWindow for FrameStatsWindow {
    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        if self
            .updated
            .is_none_or(|time| time.elapsed() >= REFRESH_INTERVAL)
        {
            self.refresh(ctx);
        }
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| self.contents(ui, ctx));
        // The editor is idle when nothing changes; keep the numbers fresh.
        ui.ctx().request_repaint_after(REFRESH_INTERVAL);
    }
}

impl FrameStatsWindow {
    fn refresh(&mut self, ctx: &EditorContext<'_>) {
        self.shown = ctx.scene().frame_rate().summary();
        let scene = ctx.scene().scene();
        let world = scene.world();
        (self.objects, self.meshes) = (0, 0);
        scene.visit_active(|entity, _| {
            self.objects += 1;
            self.meshes += usize::from(renderer_of(world, entity).is_some());
        });
        self.updated = Some(Instant::now());
    }

    fn contents(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let is_playing = ctx.scene().play_state() != PlayState::Stopped;
        ui.horizontal(|ui| {
            let fps = format!("{} FPS", format_rate(self.shown.current));
            let color = if is_playing {
                theme::TEXT_STRONG
            } else {
                theme::TEXT_WEAK
            };
            ui.label(RichText::new(fps).font(theme::bold(24.0)).color(color));
            if let Some(fps) = self.shown.current {
                ui.weak(format!("{:.2} ms", 1000.0 / fps));
            }
        });
        if self.shown.current.is_none() {
            ui.weak("Play the game to measure it.");
        } else if !is_playing {
            ui.weak("Results of the last game.");
        }
        graph(ui, ctx.scene().frame_rate());
        row(ui, "Average FPS", &format_rate(self.shown.average));
        row(ui, "1% Low FPS", &format_rate(self.shown.one_percent_low));
        row(ui, "Worst Frame", &format_time(self.shown.worst));
        let frames = ctx.scene().frame_rate().frames();
        row(ui, "Frames", &frames.to_string());
        ui.horizontal(|ui| {
            if ui
                .button("Reset")
                .on_hover_text("Measures again from now on, for example after loading")
                .clicked()
            {
                ctx.scene_mut().reset_frame_rate();
                self.updated = None;
            }
            vertical_sync(ui, ctx);
        });

        theme::group_title(ui, "Scene");
        let drawn = ctx.render_stats();
        row(ui, "Active Objects", &grouped(self.objects as u64));
        row(ui, "With a Mesh", &grouped(self.meshes as u64));
        row(ui, "Drawn Objects", &grouped(u64::from(drawn.objects)));
        row(ui, "Drawn Triangles", &grouped(drawn.triangles));
        if is_playing {
            let physics = ctx.scene().physics_stats();
            row(ui, "Physics Step", &format_time(Some(physics.step_time)));
            let moving = grouped(physics.active_bodies as u64);
            row(ui, "Moving Objects", &moving);
        }
        theme::group_title(ui, "Editor");
        let editor = ctx.engine().frame_stats().average();
        row(ui, "Editor Frame", &format_time(editor));
        ui.add_space(4.0);
        ui.weak(
            "All open windows of the editor take part in these times. For a measurement, \
             close the Scene window and use `cargo run --release`.",
        );
    }
}

/// V-Sync limits the frame rate, so it has to be easy to find here.
fn vertical_sync(ui: &mut Ui, ctx: &mut EditorContext<'_>) {
    let Some(project) = ctx.project() else {
        return;
    };
    let Ok(mut graphics) = project.settings.get::<GraphicsSettings>() else {
        return;
    };
    let checkbox = theme::checkbox(ui, &mut graphics.vertical_sync, "V-Sync", false);
    if checkbox
        .on_hover_text("Limits the frame rate to that of the screen while the game runs")
        .changed()
        && let Err(error) = project.settings.set(&graphics)
    {
        log::error!("could not change V-Sync: {error}");
    }
    if graphics.frame_rate_limit > 0 {
        ui.weak(format!("Limit: {} FPS", graphics.frame_rate_limit));
    }
}

/// One bar for each of the last frames, the newest on the right.
fn graph(ui: &mut Ui, frames: &FrameRate) {
    let size = vec2(ui.available_width(), GRAPH_HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, theme::CORNER, theme::INPUT);
    let count = (rect.width() / BAR_WIDTH) as usize;
    let longest = frames.recent().take(count).max().unwrap_or_default();
    let top = longest.max(MIN_GRAPH_TIME).as_secs_f32() * 1.1;
    let height = |seconds: f32| seconds / top * rect.height();
    for (index, frame) in frames.recent().take(count).enumerate() {
        let seconds = frame.as_secs_f32();
        let color = match seconds {
            // A little more than the time of a frame at 60 and 30 FPS.
            s if s < 1.0 / 58.0 => GOOD,
            s if s < 1.0 / 29.0 => SLOW,
            _ => BAD,
        };
        let right = rect.right() - index as f32 * BAR_WIDTH;
        let bar = Rect::from_min_max(
            egui::pos2(right - BAR_WIDTH, rect.bottom() - height(seconds)),
            egui::pos2(right, rect.bottom()),
        );
        painter.rect_filled(bar, 0.0, color);
    }
    let mut last = f32::INFINITY;
    for (fps, seconds) in [(60, 1.0 / 60.0), (30, 1.0 / 30.0), (10, 0.1)] {
        let y = rect.bottom() - height(seconds);
        // Not if there is no space for the text.
        if y < rect.top() + 12.0 || last - y < 14.0 {
            continue;
        }
        last = y;
        painter.hline(rect.x_range(), y, Stroke::new(1.0, theme::TEXT_WEAK));
        let text = painter.layout_no_wrap(
            format!("{fps} FPS"),
            FontId::proportional(10.0),
            theme::TEXT_STRONG,
        );
        let position = egui::pos2(rect.left() + 2.0, y - text.size().y - 1.0);
        let background = Rect::from_min_size(position, text.size());
        painter.rect_filled(background, 0.0, theme::INPUT);
        painter.galley(position, text, theme::TEXT_STRONG);
    }
}

fn row(ui: &mut Ui, label: &str, value: &str) {
    theme::property(ui, label, |ui| {
        ui.label(value);
    });
}

fn format_rate(rate: Option<f64>) -> String {
    match rate {
        Some(rate) if rate < 100.0 => format!("{rate:.1}"),
        Some(rate) => format!("{rate:.0}"),
        None => theme::MIXED.to_owned(),
    }
}

fn format_time(time: Option<Duration>) -> String {
    match time {
        Some(time) => format!("{:.2} ms", time.as_secs_f64() * 1000.0),
        None => theme::MIXED.to_owned(),
    }
}

/// Writes 1234567 as `1 234 567`.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut result = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            result.push(' ');
        }
        result.push(digit);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_readable() {
        assert_eq!(format_time(Some(Duration::from_micros(1234))), "1.23 ms");
        assert_eq!(format_time(None), "—");
        assert_eq!(format_rate(Some(59.94)), "59.9");
        assert_eq!(format_rate(Some(1234.5)), "1234");
        assert_eq!(grouped(7), "7");
        assert_eq!(grouped(1000), "1 000");
        assert_eq!(grouped(1_234_567), "1 234 567");
    }
}
