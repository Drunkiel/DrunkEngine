use std::time::Duration;

use egui::Ui;
use engine_editor::{EditorContext, EditorWindow};

const REFRESH_INTERVAL: Duration = Duration::from_millis(500);

/// Shows how much CPU time the editor needs per frame.
pub struct FrameStatsWindow;

impl EditorWindow for FrameStatsWindow {
    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let stats = ctx.engine().frame_stats();
        ui.label(format!("Frames drawn: {}", stats.frame_count()));
        ui.label(format!("Last: {}", format_time(stats.last())));
        ui.label(format!("Average: {}", format_time(stats.average())));
        ui.label(format!("Worst: {}", format_time(stats.worst())));
        ui.separator();
        ui.label("CPU time per frame, including waiting for the GPU.");

        // The editor is idle when nothing changes; keep the numbers fresh.
        ui.ctx().request_repaint_after(REFRESH_INTERVAL);
    }
}

fn format_time(time: Option<Duration>) -> String {
    match time {
        Some(time) => format!("{:.2} ms", time.as_secs_f64() * 1000.0),
        None => "no data".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_time_in_milliseconds() {
        assert_eq!(format_time(Some(Duration::from_micros(1234))), "1.23 ms");
        assert_eq!(format_time(None), "no data");
    }
}
