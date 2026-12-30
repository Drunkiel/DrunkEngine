//! The Audio Mixer: groups of sounds with their volume and effects. It is a page of the
//! project settings, which also has a window of its own.

use egui::{
    Color32, ComboBox, DragValue, Frame, Margin, Rect, ScrollArea, Sense, Ui, UiBuilder, vec2,
};
use engine_editor::{
    EditorContext, EditorWindow, SceneEditor,
    engine_project::{
        Project, SettingsSection,
        sections::{MASTER_GROUP, MixerGroup, MixerSettings},
    },
    theme::{self, icons, kind},
};

const STRIP: f32 = 176.0;
const FADER: f32 = 150.0;
/// In decibels.
const LOWEST: f32 = -80.0;
const HIGHEST: f32 = 20.0;

#[derive(Default)]
pub struct AudioMixerWindow;

impl EditorWindow for AudioMixerWindow {
    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        if ctx.project().is_none() {
            let text = "Create or open a project in the File menu to mix its sounds.";
            theme::empty_state(ui, icons::SOUND, text);
            return;
        }
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| ctx.show_settings_page(MixerSettings::ID, ui));
    }
}

enum Action {
    Add,
    Remove(usize),
    /// The group and its old name.
    Renamed(usize, String),
}

pub fn page(ui: &mut Ui, mixer: &mut MixerSettings, _: &mut Project, scene: &SceneEditor) {
    let levels = scene.mixer_levels();
    let mut action = None;
    ScrollArea::horizontal()
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                for index in 0..mixer.groups.len() {
                    ui.push_id(index, |ui| {
                        let level = levels.get(index).copied().unwrap_or_default();
                        strip(ui, mixer, index, level, &mut action);
                    });
                }
                if ui.button("Add Group").clicked() {
                    action = Some(Action::Add);
                }
            });
        });
    ui.weak("Choose the group of an Audio Source in its field \"Output\".");
    match action {
        Some(Action::Add) => {
            let name = unused_name(mixer, "New Group", None);
            mixer.groups.push(MixerGroup {
                name,
                ..Default::default()
            });
        }
        Some(Action::Remove(index)) => {
            // What went into it goes on to where it went.
            let removed = mixer.groups.remove(index);
            for group in &mut mixer.groups {
                if group.parent == removed.name {
                    group.parent.clone_from(&removed.parent);
                }
            }
        }
        Some(Action::Renamed(index, old)) => {
            let name = unused_name(mixer, &mixer.groups[index].name, Some(index));
            for group in &mut mixer.groups {
                if group.parent == old {
                    group.parent.clone_from(&name);
                }
            }
            mixer.groups[index].name = name;
        }
        None => {}
    }
}

fn unused_name(mixer: &MixerSettings, name: &str, except: Option<usize>) -> String {
    let name = if name.trim().is_empty() {
        "Group"
    } else {
        name.trim()
    };
    let is_used = |name: &str| {
        let mut groups = mixer.groups.iter().enumerate();
        groups.any(|(index, group)| Some(index) != except && group.name == name)
    };
    let others = (1..).map(|number| format!("{name} {number}"));
    let mut names = std::iter::once(name.to_owned()).chain(others);
    names.find(|name| !is_used(name)).unwrap_or_default()
}

fn strip(
    ui: &mut Ui,
    mixer: &mut MixerSettings,
    index: usize,
    level: [f32; 2],
    action: &mut Option<Action>,
) {
    let frame = Frame::new()
        .fill(theme::SECTION)
        .corner_radius(theme::CORNER)
        .inner_margin(Margin::same(8));
    let before: Vec<String> = mixer.groups[..index]
        .iter()
        .map(|g| g.name.clone())
        .collect();
    let parent = mixer.parent_of(index).map(|parent| before[parent].clone());
    let group = &mut mixer.groups[index];
    frame.show(ui, |ui| {
        ui.vertical(|ui| {
            ui.set_width(STRIP);
            match parent {
                None => {
                    // As high as the fields of the other groups.
                    for text in [theme::title(MASTER_GROUP), "All sounds".into()] {
                        ui.horizontal(|ui| {
                            ui.set_min_height(ui.spacing().interact_size.y);
                            ui.label(text);
                        });
                    }
                }
                Some(parent) => {
                    ui.horizontal(|ui| {
                        name_field(ui, group, index, action);
                        if theme::icon_button(ui, icons::TRASH, "Remove the group").clicked() {
                            *action = Some(Action::Remove(index));
                        }
                    });
                    ComboBox::from_id_salt("parent")
                        .selected_text(format!("→ {parent}"))
                        .width(STRIP)
                        .show_ui(ui, |ui| {
                            for name in &before {
                                if ui.selectable_label(*name == parent, name).clicked() {
                                    group.parent.clone_from(name);
                                }
                            }
                        });
                }
            }
            ui.add_space(theme::SPACE);
            ui.horizontal(|ui| {
                meter(ui, level);
                fader(ui, &mut group.volume);
                ui.vertical(|ui| {
                    let volume = DragValue::new(&mut group.volume)
                        .range(LOWEST..=HIGHEST)
                        .speed(0.2)
                        .max_decimals(1)
                        .suffix(" dB");
                    ui.add_sized(vec2(78.0, 22.0), volume);
                    switch(ui, &mut group.mute, "Mute", theme::ERROR);
                    switch(ui, &mut group.solo, "Solo", kind::SOUND);
                    if ui.button("Reset").on_hover_text("Volume 0 dB").clicked() {
                        group.volume = 0.0;
                    }
                });
            });
            ui.add_space(theme::SPACE);
            effects(ui, group);
        });
    });
}

fn name_field(ui: &mut Ui, group: &mut MixerGroup, index: usize, action: &mut Option<Action>) {
    // The name is only used when it is complete, because others refer to it.
    let id = ui.id().with("name");
    let mut text = ui
        .data(|data| data.get_temp::<String>(id))
        .unwrap_or_else(|| group.name.clone());
    let edit = egui::TextEdit::singleline(&mut text).desired_width(STRIP - 40.0);
    let response = ui.add(edit);
    if response.has_focus() {
        ui.data_mut(|data| data.insert_temp(id, text));
    } else {
        ui.data_mut(|data| data.remove_temp::<String>(id));
        if response.lost_focus() && text != group.name {
            let old = std::mem::replace(&mut group.name, text);
            *action = Some(Action::Renamed(index, old));
        }
    }
}

fn switch(ui: &mut Ui, is_on: &mut bool, text: &str, color: Color32) {
    let label = egui::RichText::new(text);
    let button = if *is_on {
        egui::Button::new(label.color(theme::APP_BACKGROUND)).fill(color)
    } else {
        egui::Button::new(label)
    };
    if ui.add_sized(vec2(78.0, 22.0), button).clicked() {
        *is_on = !*is_on;
    }
}

/// Decibels to the place on a fader from 0 to 1. Half of it is for -20 to 20.
fn to_place(volume: f32) -> f32 {
    if volume < -20.0 {
        (volume - LOWEST) / (-20.0 - LOWEST) * 0.4
    } else {
        0.4 + (volume + 20.0) / (HIGHEST + 20.0) * 0.6
    }
    .clamp(0.0, 1.0)
}

fn from_place(place: f32) -> f32 {
    if place < 0.4 {
        LOWEST + place / 0.4 * (-20.0 - LOWEST)
    } else {
        -20.0 + (place - 0.4) / 0.6 * (HIGHEST + 20.0)
    }
}

fn meter(ui: &mut Ui, level: [f32; 2]) {
    let (rect, _) = ui.allocate_exact_size(vec2(15.0, FADER), Sense::hover());
    for (ear, level) in level.into_iter().enumerate() {
        let left = rect.left() + ear as f32 * 8.0;
        let bar = Rect::from_x_y_ranges(left..=left + 7.0, rect.y_range());
        ui.painter().rect_filled(bar, 1.0, theme::INPUT);
        let place = to_place(20.0 * level.max(1e-6).log10());
        let mut filled = bar;
        filled.min.y = bar.bottom() - bar.height() * place;
        let color = match level {
            level if level >= 1.0 => theme::ERROR,
            level if level > 0.5 => theme::WARNING,
            _ => kind::PHYSICS,
        };
        ui.painter().rect_filled(filled, 1.0, color);
    }
}

fn fader(ui: &mut Ui, volume: &mut f32) {
    let (rect, response) = ui.allocate_exact_size(vec2(46.0, FADER), Sense::click_and_drag());
    let painter = ui.painter();
    let line = Rect::from_center_size(rect.center() - vec2(12.0, 0.0), vec2(3.0, rect.height()));
    painter.rect_filled(line, 1.0, theme::INPUT);
    for mark in [20.0, 10.0, 0.0, -10.0, -20.0, -40.0, LOWEST] {
        let y = rect.bottom() - rect.height() * to_place(mark);
        painter.text(
            egui::pos2(rect.right(), y.clamp(rect.top() + 5.0, rect.bottom() - 5.0)),
            egui::Align2::RIGHT_CENTER,
            format!("{mark}"),
            egui::FontId::proportional(9.0),
            theme::TEXT_WEAK,
        );
    }
    if response.double_clicked() {
        *volume = 0.0;
    } else if response.dragged()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let place = ((rect.bottom() - pointer.y) / rect.height()).clamp(0.0, 1.0);
        let new = from_place(place);
        // Easy to find again.
        *volume = if new.abs() < 0.7 {
            0.0
        } else {
            (new * 10.0).round() / 10.0
        };
    }
    let y = rect.bottom() - rect.height() * to_place(*volume);
    let handle = Rect::from_center_size(egui::pos2(line.center().x, y), vec2(20.0, 9.0));
    let color = if response.dragged() || response.hovered() {
        theme::TEXT_STRONG
    } else {
        theme::TEXT
    };
    painter.rect_filled(handle, 2.0, color);
    painter.hline(handle.x_range(), y, egui::Stroke::new(1.0, theme::BORDER));
}

/// A check mark, and rows below it while it is set.
fn effect<T: Default>(
    ui: &mut Ui,
    title: &str,
    hint: &str,
    value: &mut Option<T>,
    first: T,
    rows: impl FnOnce(&mut Ui, &mut T),
) {
    let mut is_on = value.is_some();
    if theme::checkbox(ui, &mut is_on, title, false)
        .on_hover_text(hint)
        .changed()
    {
        *value = is_on.then_some(first);
    }
    if let Some(value) = value {
        let mut rect = ui.available_rect_before_wrap();
        rect.min.x += 14.0;
        let mut inner = ui.new_child(UiBuilder::new().max_rect(rect));
        inner.push_id(title, |ui| rows(ui, value));
        let used = inner.min_rect();
        ui.allocate_rect(used, Sense::hover());
    }
}

fn row(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    speed: f32,
    suffix: &str,
) {
    theme::property(ui, label, |ui| {
        let field = DragValue::new(value)
            .range(range)
            .speed(speed)
            .max_decimals(2)
            .suffix(suffix);
        ui.add_sized(vec2(ui.available_width(), 20.0), field);
    });
}

fn effects(ui: &mut Ui, group: &mut MixerGroup) {
    use engine_editor::engine_project::sections::{Echo, Reverb};
    let effects = &mut group.effects;
    let hint = "Takes away high tones, as if behind a wall";
    effect(
        ui,
        "Low Pass",
        hint,
        &mut effects.low_pass,
        1000.0,
        |ui, value| {
            row(ui, "Up to", value, 10.0..=22_000.0, 20.0, " Hz");
        },
    );
    let hint = "Takes away low tones, as in a telephone";
    effect(
        ui,
        "High Pass",
        hint,
        &mut effects.high_pass,
        500.0,
        |ui, value| {
            row(ui, "From", value, 10.0..=22_000.0, 10.0, " Hz");
        },
    );
    let hint = "Repeats the sounds";
    effect(
        ui,
        "Echo",
        hint,
        &mut effects.echo,
        Echo::default(),
        |ui, echo| {
            row(ui, "Delay", &mut echo.delay, 0.01..=2.0, 0.01, " s");
            row(ui, "Decay", &mut echo.decay, 0.0..=0.95, 0.01, "");
            row(ui, "Amount", &mut echo.amount, 0.0..=1.0, 0.01, "");
        },
    );
    let hint = "The sounds are in a room";
    effect(
        ui,
        "Reverb",
        hint,
        &mut effects.reverb,
        Reverb::default(),
        |ui, reverb| {
            row(ui, "Size", &mut reverb.size, 0.0..=1.0, 0.01, "");
            row(ui, "Amount", &mut reverb.amount, 0.0..=1.0, 0.01, "");
        },
    );
}
