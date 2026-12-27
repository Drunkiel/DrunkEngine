use egui::{Align, Frame, Layout, Margin, RichText, ScrollArea, Ui};
use engine_core::{LogBuffer, logging::LogEntry};
use engine_editor::{EditorContext, EditorWindow, theme};
use log::Level;

/// Shows messages logged through the `log` macros.
pub struct Console {
    errors: bool,
    warnings: bool,
    info: bool,
}

impl Default for Console {
    fn default() -> Self {
        Self {
            errors: true,
            warnings: true,
            info: true,
        }
    }
}

/// Debug and trace messages are shown together with info.
fn category(level: Level) -> Level {
    level.min(Level::Info)
}

impl Console {
    fn is_visible(&self, level: Level) -> bool {
        match category(level) {
            Level::Error => self.errors,
            Level::Warn => self.warnings,
            _ => self.info,
        }
    }
}

impl EditorWindow for Console {
    fn toolbar(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let log = ctx.engine().log();
        if ui.button("Clear").clicked() {
            log.clear();
        }
        // Right to left, so errors end up last, at the edge of the window.
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            level_toggle(ui, log, Level::Error, &mut self.errors);
            level_toggle(ui, log, Level::Warn, &mut self.warnings);
            level_toggle(ui, log, Level::Info, &mut self.info);
        });
    }

    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let entries = ctx
            .engine()
            .log()
            .snapshot(|entry| self.is_visible(entry.level));
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (index, entry) in entries.iter().enumerate() {
                    log_row(ui, entry, index % 2 == 1);
                }
            });
    }
}

/// Shows how many messages of a level there are; a click shows or hides them.
fn level_toggle(ui: &mut Ui, log: &LogBuffer, level: Level, shown: &mut bool) {
    let count = log.count(|entry| category(entry.level) == level);
    ui.toggle_value(shown, count.to_string());
    if theme::log_level_icon(ui, level).clicked() {
        *shown = !*shown;
    }
    ui.add_space(4.0);
}

fn log_row(ui: &mut Ui, entry: &LogEntry, alternate: bool) {
    let fill = if alternate {
        theme::ROW_ALTERNATE
    } else {
        theme::WINDOW
    };
    Frame::new()
        .fill(fill)
        .inner_margin(Margin::symmetric(4, 3))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_top(|ui| {
                theme::log_level_icon(ui, entry.level);
                ui.vertical(|ui| {
                    ui.label(&entry.message);
                    ui.label(RichText::new(&entry.target).small().weak());
                });
            });
        });
}
