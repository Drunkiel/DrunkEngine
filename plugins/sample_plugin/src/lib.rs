//! Example editor extension. Copy this crate to start your own tool.

use bevy_ecs::{
    component::Component,
    system::{Query, Res},
};
use bevy_reflect::{Reflect, std_traits::ReflectDefault};
use engine_editor::{
    EditorContext, EditorEvent, EditorExtension, EditorRegistrar, EditorWindow, GamePlugin,
    GameRegistrar, Placement, RegistryError, SettingsPage, WindowDescriptor,
    egui::{TextEdit, Ui},
    engine_project::SettingsSection,
    engine_scene::{
        components::{Time, Transform},
        glam::Vec3,
    },
    theme::{
        self,
        icons::{Icon, Mark},
    },
};
use serde::{Deserialize, Serialize};

pub struct SamplePlugin;

/// A page with lines of text. `theme::icons` has icons that are ready to use.
const NOTE: Icon = Icon::new(&[
    Mark::Frame((3.0, 1.5), (13.0, 14.5), 1.2),
    Mark::Line(&[(5.5, 5.5), (10.5, 5.5)]),
    Mark::Line(&[(5.5, 8.5), (10.5, 8.5)]),
    Mark::Line(&[(5.5, 11.5), (8.5, 11.5)]),
]);

impl EditorExtension for SamplePlugin {
    fn name(&self) -> &str {
        "Sample plugin"
    }

    fn register(&self, registrar: &mut EditorRegistrar<'_>) -> Result<(), RegistryError> {
        registrar.register_window(
            WindowDescriptor::new("sample_plugin.notes", "Notes")
                .icon(NOTE)
                .category("Samples")
                .placement(Placement::Center)
                .allow_multiple(),
            NotesWindow::default,
        )?;
        registrar.register_settings(
            SettingsPage::new("Notes (Sample)", notes_settings).with_icon(NOTE),
        )?;
        registrar.register_plugin(self)
    }
}

/// What finished games need, too. `game_player` lists the plugin for them.
impl GamePlugin for SamplePlugin {
    fn register(&self, registrar: &mut GameRegistrar<'_>) -> Result<(), RegistryError> {
        registrar
            .register_component::<Rotator>("sample_plugin.rotator", "Rotator")?
            .function("reverse", [], Rotator::reverse)
            .function("set_speed", ["degrees"], Rotator::set_speed);
        registrar.schedule().add_systems(rotate);
        Ok(())
    }
}

/// A component. The Inspector shows its fields, scenes store them, and scripts can
/// use them.
#[derive(Component, Reflect)]
#[reflect(Default)]
struct Rotator {
    degrees_per_second: Vec3,
}

impl Default for Rotator {
    fn default() -> Self {
        Self {
            degrees_per_second: Vec3::new(0.0, 90.0, 0.0),
        }
    }
}

/// Scripts can call these, because they are registered as functions:
/// `GetComponent<Rotator>().Reverse()`.
impl Rotator {
    fn reverse(&mut self) {
        self.degrees_per_second = -self.degrees_per_second;
    }

    /// Keeps the direction.
    fn set_speed(&mut self, degrees: f32) {
        self.degrees_per_second = self.degrees_per_second.normalize_or(Vec3::Y) * degrees;
    }
}

/// A system. It runs once per frame while the game is playing.
fn rotate(time: Res<Time>, mut objects: Query<(&Rotator, &mut Transform)>) {
    for (rotator, mut transform) in &mut objects {
        let rotation = transform.rotation + rotator.degrees_per_second * time.delta;
        transform.rotation = rotation % 360.0;
    }
}

/// Saved in `ProjectSettings/sample_plugin.notes.json` of the project.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct NotesSettings {
    initial_text: String,
}

impl SettingsSection for NotesSettings {
    const ID: &'static str = "sample_plugin.notes";
}

fn notes_settings(ui: &mut Ui, settings: &mut NotesSettings) {
    theme::property(ui, "Text of New Notes", |ui| {
        ui.add(TextEdit::singleline(&mut settings.initial_text).desired_width(f32::INFINITY));
    });
}

/// Every instance keeps its own text.
#[derive(Default)]
struct NotesWindow {
    text: String,
    last_event: Option<String>,
}

impl EditorWindow for NotesWindow {
    fn on_open(&mut self, ctx: &mut EditorContext<'_>) {
        let Some(project) = ctx.project() else {
            return;
        };
        match project.settings.get::<NotesSettings>() {
            Ok(settings) => self.text = settings.initial_text,
            Err(error) => log::warn!("could not read the settings of notes: {error}"),
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        if ui.button("Log text").clicked() {
            log::info!("{}", self.text);
        }
        if ui.button("New note").clicked() {
            ctx.open_window("sample_plugin.notes");
        }
        if ui.button("Close").clicked() {
            ctx.close_self();
        }
    }

    fn ui(&mut self, ui: &mut Ui, _ctx: &mut EditorContext<'_>) {
        if let Some(event) = &self.last_event {
            ui.label(format!("Last event: {event}"));
        }
        ui.add(TextEdit::multiline(&mut self.text).desired_width(f32::INFINITY));
    }

    fn on_event(&mut self, event: &EditorEvent, _ctx: &mut EditorContext<'_>) {
        self.last_event = match event {
            EditorEvent::WindowOpened { window_id, .. } => Some(format!("opened {window_id}")),
            EditorEvent::WindowClosed { window_id, .. } => Some(format!("closed {window_id}")),
            _ => return,
        };
    }
}
