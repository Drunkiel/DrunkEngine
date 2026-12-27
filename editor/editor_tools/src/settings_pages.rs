//! Settings pages for the sections of the engine.

use std::ops::RangeInclusive;

use egui::{ComboBox, DragValue, Frame, Margin, RichText, Slider, TextEdit, Ui, emath::Numeric};
use engine_editor::{
    EditorRegistrar, RegistryError, SettingsPage,
    engine_project::sections::{
        AntiAliasing, AudioSettings, GraphicsSettings, InputAxis, InputSettings, PhysicsSettings,
        PlayerSettings, SpeakerMode, TagsAndLayers, TimeSettings, WindowMode,
    },
    theme::{self, property},
};

pub fn register(registrar: &mut EditorRegistrar<'_>) -> Result<(), RegistryError> {
    registrar.register_settings(SettingsPage::new("Player", player))?;
    registrar.register_settings(SettingsPage::new("Time", time))?;
    registrar.register_settings(SettingsPage::new("Graphics", graphics))?;
    registrar.register_settings(SettingsPage::new("Physics", physics))?;
    registrar.register_settings(SettingsPage::new("Input", input))?;
    registrar.register_settings(SettingsPage::new("Audio", audio))?;
    registrar.register_settings(SettingsPage::new("Tags and Layers", tags_and_layers))
}

/// Shown on pages whose values nothing reads yet. Remove it from a page
/// together with adding the system that uses the values.
fn not_used_yet(ui: &mut Ui, system: &str) {
    Frame::new()
        .fill(theme::TOOLBAR)
        .stroke((1.0, theme::BORDER))
        .inner_margin(Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_top(|ui| {
                theme::log_level_icon(ui, log::Level::Info);
                ui.label(format!(
                    "The engine has no {system} yet. These values are saved with the project, \
                     but have no effect."
                ));
            });
        });
    ui.add_space(6.0);
}

fn player(ui: &mut Ui, player: &mut PlayerSettings) {
    not_used_yet(ui, "game runtime");
    text(ui, "Company Name", &mut player.company_name);
    text(ui, "Product Name", &mut player.product_name);
    text(ui, "Version", &mut player.version);
    ui.add_space(6.0);
    choice(
        ui,
        "Window Mode",
        &mut player.window_mode,
        &[
            (WindowMode::Windowed, "Windowed"),
            (WindowMode::Borderless, "Borderless Fullscreen"),
            (WindowMode::ExclusiveFullscreen, "Exclusive Fullscreen"),
        ],
    );
    number(ui, "Window Width", &mut player.window_width, 1..=16384, 1.0);
    number(
        ui,
        "Window Height",
        &mut player.window_height,
        1..=16384,
        1.0,
    );
    checkbox(ui, "Resizable Window", &mut player.resizable);
    checkbox(ui, "Run in Background", &mut player.run_in_background);
}

fn time(ui: &mut Ui, time: &mut TimeSettings) {
    number(
        ui,
        "Fixed Timestep (s)",
        &mut time.fixed_timestep,
        0.001..=1.0,
        0.001,
    );
    property(ui, "", |ui| {
        ui.label(
            RichText::new("Between two calls of FixedUpdate")
                .small()
                .weak(),
        );
    });
    number(
        ui,
        "Maximum Timestep (s)",
        &mut time.maximum_timestep,
        0.001..=10.0,
        0.001,
    );
    number(ui, "Time Scale", &mut time.time_scale, 0.0..=100.0, 0.01);
}

fn graphics(ui: &mut Ui, graphics: &mut GraphicsSettings) {
    not_used_yet(ui, "3D rendering");
    checkbox(ui, "Vertical Sync", &mut graphics.vertical_sync);
    number(
        ui,
        "Frame Rate Limit",
        &mut graphics.frame_rate_limit,
        0..=1000,
        1.0,
    );
    property(ui, "", |ui| {
        ui.label(RichText::new("0 means no limit").small().weak());
    });
    choice(
        ui,
        "Anti-Aliasing",
        &mut graphics.anti_aliasing,
        &[
            (AntiAliasing::Off, "Off"),
            (AntiAliasing::Msaa2x, "2x MSAA"),
            (AntiAliasing::Msaa4x, "4x MSAA"),
            (AntiAliasing::Msaa8x, "8x MSAA"),
        ],
    );
}

fn physics(ui: &mut Ui, physics: &mut PhysicsSettings) {
    not_used_yet(ui, "physics");
    property(ui, "Gravity (m/s²)", |ui| {
        for (axis, value) in ["X", "Y", "Z"].into_iter().zip(&mut physics.gravity) {
            ui.label(axis);
            theme::number_field(ui, DragValue::new(value).speed(0.01), 64.0);
        }
    });
    number(
        ui,
        "Solver Iterations",
        &mut physics.solver_iterations,
        1..=255,
        0.1,
    );
}

fn input(ui: &mut Ui, input: &mut InputSettings) {
    ui.label(
        RichText::new(
            "Scripts read axes with Input.GetAxis. Keys have the names of KeyCode, \
             such as W, Space, LeftArrow or Alpha1.",
        )
        .small()
        .weak(),
    );
    ui.add_space(4.0);
    let mut removed = None;
    for (index, axis) in input.axes.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            ui.horizontal(|ui| {
                ui.strong(if axis.name.is_empty() {
                    "Unnamed axis"
                } else {
                    &axis.name
                });
                if ui.button("Remove").clicked() {
                    removed = Some(index);
                }
            });
            text(ui, "Name", &mut axis.name);
            text(ui, "Negative Key", &mut axis.negative_key);
            text(ui, "Positive Key", &mut axis.positive_key);
        });
        ui.separator();
    }
    if let Some(index) = removed {
        input.axes.remove(index);
    }
    if ui.button("Add Axis").clicked() {
        input.axes.push(InputAxis::default());
    }
}

fn audio(ui: &mut Ui, audio: &mut AudioSettings) {
    not_used_yet(ui, "audio");
    property(ui, "Master Volume", |ui| {
        ui.add(Slider::new(&mut audio.master_volume, 0.0..=1.0));
    });
    choice(
        ui,
        "Speaker Mode",
        &mut audio.speaker_mode,
        &[
            (SpeakerMode::Mono, "Mono"),
            (SpeakerMode::Stereo, "Stereo"),
            (SpeakerMode::Surround51, "Surround 5.1"),
            (SpeakerMode::Surround71, "Surround 7.1"),
        ],
    );
    number(
        ui,
        "Sample Rate (Hz)",
        &mut audio.sample_rate,
        8_000..=192_000,
        100.0,
    );
}

fn tags_and_layers(ui: &mut Ui, settings: &mut TagsAndLayers) {
    not_used_yet(ui, "scenes");
    ui.strong("Tags");
    name_list(ui, "Tag", &mut settings.tags, usize::MAX, true);
    ui.add_space(8.0);
    ui.strong("Layers");
    // Objects will refer to layers by number, so removing one from the middle
    // would change the layer of others.
    name_list(
        ui,
        "Layer",
        &mut settings.layers,
        TagsAndLayers::MAX_LAYERS,
        false,
    );
}

/// `remove_any` allows removing every entry instead of only the last one.
fn name_list(ui: &mut Ui, label: &str, names: &mut Vec<String>, max: usize, remove_any: bool) {
    let last = names.len().saturating_sub(1);
    let mut removed = None;
    for (index, name) in names.iter_mut().enumerate() {
        property(ui, &format!("{label} {index}"), |ui| {
            ui.add_enabled_ui(remove_any || index == last, |ui| {
                if ui.button("Remove").clicked() {
                    removed = Some(index);
                }
            });
            ui.add(TextEdit::singleline(name).desired_width(f32::INFINITY));
        });
    }
    if let Some(index) = removed {
        names.remove(index);
    }
    ui.add_enabled_ui(names.len() < max, |ui| {
        if ui.button(format!("Add {label}")).clicked() {
            names.push(String::new());
        }
    });
}

fn text(ui: &mut Ui, label: &str, value: &mut String) {
    property(ui, label, |ui| {
        ui.add(TextEdit::singleline(value).desired_width(f32::INFINITY));
    });
}

fn checkbox(ui: &mut Ui, label: &str, value: &mut bool) {
    property(ui, label, |ui| {
        ui.checkbox(value, "");
    });
}

fn number<N: Numeric>(
    ui: &mut Ui,
    label: &str,
    value: &mut N,
    range: RangeInclusive<N>,
    speed: f64,
) {
    property(ui, label, |ui| {
        theme::number_field(ui, DragValue::new(value).range(range).speed(speed), 100.0);
    });
}

fn choice<T: Copy + PartialEq>(ui: &mut Ui, label: &str, value: &mut T, options: &[(T, &str)]) {
    let current = options
        .iter()
        .find(|(option, _)| option == value)
        .map_or("", |(_, name)| *name);
    property(ui, label, |ui| {
        ComboBox::from_id_salt(label)
            .selected_text(current)
            .width(180.0)
            .show_ui(ui, |ui| {
                for (option, name) in options {
                    ui.selectable_value(value, *option, *name);
                }
            });
    });
}
