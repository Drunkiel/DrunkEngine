use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use egui::{Align, Button, Frame, Label, Layout, Margin, RichText, ScrollArea, Sense, Ui, vec2};
use engine_core::{LogBuffer, logging::LogEntry};
use engine_editor::{
    EditorContext, EditorWindow,
    theme::{self, icons},
};
use log::Level;

use crate::MESSAGE_ID;

/// The message that the user has clicked last, for the window with its details.
#[derive(Clone, Default)]
pub struct SelectedMessage(Arc<Mutex<Option<LogEntry>>>);

impl SelectedMessage {
    fn get(&self) -> Option<LogEntry> {
        let entry = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        entry.clone()
    }

    fn set(&self, entry: Option<LogEntry>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = entry;
    }
}

/// Shows messages logged through the `log` macros. A double click opens a window with all
/// of a message.
pub struct Console {
    selected: SelectedMessage,
    errors: bool,
    warnings: bool,
    info: bool,
}

impl Console {
    pub fn new(selected: SelectedMessage) -> Self {
        Self {
            selected,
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
        let button = Button::new("Clean").fill(theme::SECTION);
        if ui
            .add(button)
            .on_hover_text("Remove all messages")
            .clicked()
        {
            log.clear();
            self.selected.set(None);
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
        if entries.is_empty() {
            theme::empty_state(ui, icons::CONSOLE, "No messages");
            return;
        }
        let selected = self.selected.get().map(|entry| entry.number);
        let mut is_opened = false;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (index, entry) in entries.iter().enumerate() {
                    let is_selected = selected == Some(entry.number);
                    let row = log_row(ui, entry, index % 2 == 1, is_selected);
                    if row.clicked() {
                        self.selected.set(Some(entry.clone()));
                    }
                    is_opened |= row.double_clicked();
                    row.context_menu(|ui| {
                        theme::style_menu(ui);
                        if theme::menu_entry(ui, icons::WINDOW, theme::TEXT, "Show Details")
                            .clicked()
                        {
                            self.selected.set(Some(entry.clone()));
                            is_opened = true;
                            ui.close();
                        }
                        if theme::menu_entry(ui, icons::COPY, theme::TEXT, "Copy").clicked() {
                            ui.ctx().copy_text(entry.message.clone());
                            ui.close();
                        }
                    });
                }
            });
        if is_opened {
            ctx.open_window(MESSAGE_ID);
        }
    }
}

/// Shows how many messages of a level there are; a click shows or hides them.
fn level_toggle(ui: &mut Ui, log: &LogBuffer, level: Level, shown: &mut bool) {
    let count = log.count(|entry| category(entry.level) == level);
    let text = theme::text_after_icon(&count.to_string(), theme::TEXT);
    let button = ui.add(egui::Button::selectable(*shown, text));
    let left = button.rect.left() + ui.spacing().button_padding.x + icons::SIZE / 2.0;
    let center = egui::pos2(left - 2.0, button.rect.center().y);
    theme::paint_log_level(ui, center, level);
    if button
        .on_hover_text("Show or hide these messages")
        .clicked()
    {
        *shown = !*shown;
    }
}

/// The first line of a message and where it comes from.
fn log_row(ui: &mut Ui, entry: &LogEntry, alternate: bool, selected: bool) -> egui::Response {
    let fill = if selected {
        theme::HIGHLIGHT
    } else if alternate {
        theme::ROW_ALTERNATE
    } else {
        theme::WINDOW
    };
    let row = Frame::new()
        .fill(fill)
        .corner_radius(theme::CORNER)
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_top(|ui| {
                theme::log_level_icon(ui, entry.level);
                if entry.count > 1 {
                    // On the right, where the numbers of all rows are below each other.
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        let count = format!("{}\u{d7}", entry.count);
                        ui.add(Label::new(RichText::new(count).strong()).selectable(false))
                            .on_hover_text("How often this message was repeated");
                        ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                            first_line(ui, entry);
                        });
                    });
                } else {
                    first_line(ui, entry);
                }
            });
        });
    let id = ui.id().with(("message", entry.number));
    ui.interact(row.response.rect, id, Sense::click())
        .on_hover_text("Double-click to see all of the message")
}

fn first_line(ui: &mut Ui, entry: &LogEntry) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
        let mut lines = entry.message.lines();
        let mut line = lines.next().unwrap_or_default().to_owned();
        if lines.next().is_some() {
            line.push_str(" ...");
        }
        ui.add(Label::new(line).selectable(false).truncate());
        let source = RichText::new(&entry.target).small().weak();
        ui.add(Label::new(source).selectable(false).truncate());
    });
}

/// All of the message that is selected in the Console.
pub struct MessageWindow {
    selected: SelectedMessage,
}

impl MessageWindow {
    pub fn new(selected: SelectedMessage) -> Self {
        Self { selected }
    }
}

impl EditorWindow for MessageWindow {
    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let Some(mut entry) = self.selected.get() else {
            let text = "Click a message in the Console to read all of it here.";
            theme::empty_state(ui, icons::CONSOLE, text);
            return;
        };
        // It may have been repeated since it was clicked.
        let number = entry.number;
        let newest = ctx.engine().log().snapshot(|entry| entry.number == number);
        if let Some(newest) = newest.into_iter().next() {
            entry = newest;
        }
        ui.horizontal(|ui| {
            theme::log_level_icon(ui, entry.level);
            ui.label(theme::title(match category(entry.level) {
                Level::Error => "Error",
                Level::Warn => "Warning",
                _ => "Message",
            }));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(Button::new("Copy")).clicked() {
                    ui.ctx().copy_text(entry.message.clone());
                }
            });
        });
        theme::property(ui, "Source", |ui| {
            ui.label(source(&entry.target));
        });
        theme::property(ui, "Time", |ui| {
            ui.label(format!("{} after the start", clock(entry.time)));
        });
        if entry.count > 1 {
            theme::property(ui, "Repeated", |ui| {
                ui.label(format!("{} times in a row", entry.count));
            });
        }
        ui.add_space(theme::SPACE);
        Frame::new()
            .fill(theme::INPUT)
            .corner_radius(theme::CORNER)
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // Can be selected, to copy only a part.
                        ui.add(Label::new(&entry.message).wrap().selectable(true));
                    });
            });
    }
}

fn source(target: &str) -> String {
    match target {
        "script" => "a C# script".to_owned(),
        _ => target.to_owned(),
    }
}

/// Hours, minutes and seconds.
fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    format!("{hours}:{minutes:02}:{:02}", seconds % 60)
}
