//! Settings pages for the sections of the engine.

use std::ops::RangeInclusive;

use egui::{ComboBox, DragValue, Grid, RichText, Slider, TextEdit, Ui, emath::Numeric};
use engine_editor::{
    EditorRegistrar, RegistryError, SceneEditor, SettingsPage,
    engine_project::{
        Project,
        sections::{
            AntiAliasing, AudioSettings, GraphicsSettings, IgnoredLayers, InputAxis, InputSettings,
            Physics2DSettings, PhysicsSettings, PlayerSettings, PresetSettings, ShadowDetail,
            SpeakerMode, TagsAndLayers, TimeSettings, WindowMode,
        },
    },
    engine_scene::assets::DEFAULT_SORTING_LAYER,
    theme::{self, icons, property},
};

use crate::audio_mixer;
use crate::preset_ui;

pub fn register(registrar: &mut EditorRegistrar<'_>) -> Result<(), RegistryError> {
    registrar.register_settings(SettingsPage::new("Player", player).with_icon(icons::GAME))?;
    registrar.register_settings(SettingsPage::new("Time", time).with_icon(icons::CLOCK))?;
    registrar
        .register_settings(SettingsPage::new("Graphics", graphics).with_icon(icons::GRAPHICS))?;
    registrar
        .register_settings(SettingsPage::with_project("Physics", physics).with_icon(icons::BODY))?;
    registrar.register_settings(
        SettingsPage::with_project("Physics 2D", physics_2d).with_icon(icons::COLLIDER),
    )?;
    registrar.register_settings(SettingsPage::new("Input", input).with_icon(icons::INPUT))?;
    registrar.register_settings(SettingsPage::new("Audio", audio).with_icon(icons::SOUND))?;
    let mixer = SettingsPage::with_scene("Audio Mixer", audio_mixer::page);
    registrar.register_settings(mixer.with_icon(icons::SOUND))?;
    registrar.register_settings(
        SettingsPage::new("Tags and Layers", tags_and_layers).with_icon(icons::SCENE),
    )?;
    let presets =
        |ui: &mut Ui, settings: &mut PresetSettings, _: &mut Project, scene: &SceneEditor| {
            preset_ui::settings_page(ui, settings, scene);
        };
    registrar
        .register_settings(SettingsPage::with_scene("Presets", presets).with_icon(icons::PRESET))
}

/// Shown on pages whose values nothing reads yet. Remove it from a page
/// together with adding the system that uses the values.
fn not_used_yet(ui: &mut Ui, system: &str) {
    let text = format!(
        "The engine has no {system} yet. These values are saved with the project, but have no \
         effect."
    );
    theme::note(ui, icons::INSPECTOR, theme::ACCENT, &text);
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
    note(
        ui,
        "Between two steps of physics and two calls of FixedUpdate",
    );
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
    checkbox(ui, "Vertical Sync", &mut graphics.vertical_sync);
    note(
        ui,
        "The game waits for the screen. Turn it off to measure the frame rate",
    );
    number(
        ui,
        "Frame Rate Limit",
        &mut graphics.frame_rate_limit,
        0..=1000,
        1.0,
    );
    note(ui, "0 means no limit");
    ui.add_space(6.0);
    choice(
        ui,
        "Shadows",
        &mut graphics.shadows,
        &[
            (ShadowDetail::Off, "Off"),
            (ShadowDetail::Low, "Low (1024 pixels)"),
            (ShadowDetail::Medium, "Medium (2048 pixels)"),
            (ShadowDetail::High, "High (4096 pixels)"),
        ],
    );
    let distance = &mut graphics.shadow_distance;
    number(ui, "Shadow Distance", distance, 1.0..=10_000.0, 1.0);
    note(ui, "In meters. Shadows are sharper with a shorter distance");
    ui.add_space(6.0);
    note(ui, "Not used yet. Scenes are always drawn with 4x MSAA");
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

fn physics(ui: &mut Ui, physics: &mut PhysicsSettings, project: &mut Project) {
    gravity(ui, &mut physics.gravity);
    solver_iterations(ui, &mut physics.solver_iterations);
    layer_collisions(ui, &mut physics.ignored_layers, project);
}

fn physics_2d(ui: &mut Ui, physics: &mut Physics2DSettings, project: &mut Project) {
    gravity(ui, &mut physics.gravity);
    solver_iterations(ui, &mut physics.solver_iterations);
    layer_collisions(ui, &mut physics.ignored_layers, project);
}

fn gravity(ui: &mut Ui, gravity: &mut [f64]) {
    property(ui, "Gravity (m/s²)", |ui| {
        for (axis, value) in ["X", "Y", "Z"].into_iter().zip(gravity) {
            ui.label(axis);
            theme::number_field(ui, DragValue::new(value).speed(0.01), 64.0);
        }
    });
}

fn solver_iterations(ui: &mut Ui, iterations: &mut u32) {
    number(ui, "Solver Iterations", iterations, 1..=255, 0.1);
    note(ui, "More are more exact, but take more time");
}

fn layer_collisions(ui: &mut Ui, ignored: &mut IgnoredLayers, project: &mut Project) {
    ui.add_space(8.0);
    theme::group_title(ui, "Layer Collision Matrix");
    match project.settings.get::<TagsAndLayers>() {
        Ok(layers) => layer_matrix(ui, ignored, &layers.layers),
        Err(error) => {
            ui.label(RichText::new(error.to_string()).color(theme::ERROR));
        }
    }
}

/// Which layers collide with each other. Shows only layers with a name.
fn layer_matrix(ui: &mut Ui, ignored: &mut IgnoredLayers, names: &[String]) {
    let layers: Vec<_> = (0_u8..)
        .zip(names)
        .filter(|(_, name)| !name.is_empty())
        .collect();
    Grid::new("layer_matrix")
        .spacing([6.0, 2.0])
        .show(ui, |ui| {
            ui.label("");
            for (layer, name) in &layers {
                ui.vertical_centered(|ui| ui.label(layer.to_string()).on_hover_text(*name));
            }
            ui.end_row();
            for (row, (layer, name)) in layers.iter().enumerate() {
                ui.label(format!("{layer}  {name}"));
                // Every pair is shown once.
                for (other, other_name) in &layers[..=row] {
                    let mut collide = ignored.collide(*layer, *other);
                    let checkbox = theme::checkbox(ui, &mut collide, "", false);
                    if checkbox
                        .on_hover_text(format!("{name} / {other_name}"))
                        .changed()
                    {
                        ignored.set_collide(*layer, *other, collide);
                    }
                }
                ui.end_row();
            }
        });
}

fn input(ui: &mut Ui, input: &mut InputSettings) {
    ui.label(
        RichText::new(
            "Scripts read axes with Input.GetAxis. Keys have the names of KeyCode, \
             such as W, Space, LeftArrow or Alpha1. For gamepads, and for controls that the \
             player can change, use a file with input actions: Create, Input Actions in the \
             Project window.",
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
            (SpeakerMode::Surround51, "Surround 5.1 (only in front)"),
            (SpeakerMode::Surround71, "Surround 7.1 (only in front)"),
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
    theme::group_title(ui, "Tags");
    note(ui, "Not used yet. They are only saved with the project.");
    name_list(ui, "Tag", &mut settings.tags, usize::MAX, true);
    ui.add_space(8.0);
    theme::group_title(ui, "Layers");
    note(ui, "Every object has one of these, see the Inspector.");
    // Objects refer to layers by number, so removing one from the middle
    // would change the layer of others.
    name_list(
        ui,
        "Layer",
        &mut settings.layers,
        TagsAndLayers::MAX_LAYERS,
        false,
    );
    ui.add_space(8.0);
    theme::group_title(ui, "Sorting Layers");
    note(
        ui,
        "Sprites in later layers are in front. Objects refer to layers by name, so after \
         renaming one, choose it again in the Sprite Renderers.",
    );
    sorting_layers(ui, &mut settings.sorting_layers);
}

fn sorting_layers(ui: &mut Ui, layers: &mut Vec<String>) {
    let count = layers.len();
    let mut removed = None;
    let mut swapped = None;
    for (index, name) in layers.iter_mut().enumerate() {
        // Sprites whose layer does not exist are in this one.
        let is_default = name == DEFAULT_SORTING_LAYER;
        property(ui, &format!("Sorting Layer {index}"), |ui| {
            ui.add_enabled_ui(!is_default, |ui| {
                if theme::icon_button(ui, icons::TRASH, "Remove").clicked() {
                    removed = Some(index);
                }
            });
            ui.add_enabled_ui(index > 0, |ui| {
                if ui.button("Up").clicked() {
                    swapped = Some(index - 1);
                }
            });
            ui.add_enabled_ui(index + 1 < count, |ui| {
                if ui.button("Down").clicked() {
                    swapped = Some(index);
                }
            });
            ui.add_enabled_ui(!is_default, |ui| {
                ui.add(TextEdit::singleline(name).desired_width(f32::INFINITY));
            });
        });
    }
    if let Some(index) = swapped {
        layers.swap(index, index + 1);
    }
    if let Some(index) = removed {
        layers.remove(index);
    }
    if ui.button("Add Sorting Layer").clicked() {
        layers.push(format!("New Layer {}", layers.len()));
    }
}

/// `remove_any` allows removing every entry instead of only the last one.
fn name_list(ui: &mut Ui, label: &str, names: &mut Vec<String>, max: usize, remove_any: bool) {
    let last = names.len().saturating_sub(1);
    let mut removed = None;
    for (index, name) in names.iter_mut().enumerate() {
        property(ui, &format!("{label} {index}"), |ui| {
            ui.add_enabled_ui(remove_any || index == last, |ui| {
                if theme::icon_button(ui, icons::TRASH, "Remove").clicked() {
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

fn note(ui: &mut Ui, text: &str) {
    property(ui, "", |ui| {
        ui.label(RichText::new(text).small().weak());
    });
}

fn text(ui: &mut Ui, label: &str, value: &mut String) {
    property(ui, label, |ui| {
        ui.add(TextEdit::singleline(value).desired_width(f32::INFINITY));
    });
}

fn checkbox(ui: &mut Ui, label: &str, value: &mut bool) {
    property(ui, label, |ui| {
        theme::checkbox(ui, value, "", false);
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
