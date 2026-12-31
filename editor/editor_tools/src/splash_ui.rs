//! The page of the project settings for the logos that are seen while a game starts.

use egui::{Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use engine_editor::{
    SceneEditor,
    engine_game::splash::{self, Splash},
    engine_project::{
        Project,
        sections::{LogoPosition, PlayerSettings, SplashSettings},
    },
    theme::{self, icons, property},
};

use crate::{
    asset_fields::texture_field,
    settings_pages::{checkbox, note, number},
};

/// What the preview remembers. It is replaced when the logo is another one.
#[derive(Clone)]
struct Preview {
    /// The version of the logo.
    version: Option<u64>,
    splash: std::sync::Arc<Splash>,
    /// When the user has pressed Play.
    started_at: Option<f64>,
}

pub fn page(ui: &mut Ui, splash: &mut SplashSettings, project: &mut Project, scene: &SceneEditor) {
    checkbox(ui, "Show Splash Screen", &mut splash.enabled);
    if !splash.enabled {
        note(
            ui,
            "Games then start with their first scene, after a moment to load it",
        );
        return;
    }
    let name = project.settings.get::<PlayerSettings>().unwrap_or_default();
    preview(ui, splash, &name, scene);
    ui.add_space(theme::SPACE);

    property(ui, "Background", |ui| {
        let mut color = splash.background.map(|part| (part * 255.0).round() as u8);
        if ui.color_edit_button_srgb(&mut color).changed() {
            splash.background = color.map(|part| f32::from(part) / 255.0);
        }
    });
    number(ui, "Duration (s)", &mut splash.duration, 0.0..=30.0, 0.05);
    note(ui, "Longer if the game takes more time to load");
    number(ui, "Fade (s)", &mut splash.fade, 0.0..=5.0, 0.02);
    checkbox(ui, "Can Be Skipped", &mut splash.can_skip);

    ui.add_space(theme::SPACE);
    theme::group_title(ui, "Your Logo");
    checkbox(ui, "Show", &mut splash.show_logo);
    if splash.show_logo {
        property(ui, "Image", |ui| {
            if let Some(texture) = texture_field(ui, scene.assets(), splash.logo.into(), false) {
                splash.logo = texture.asset;
            }
        });
        if splash.logo == 0 {
            note(ui, "Without an image, the Product Name is shown");
        }
        placement(ui, "logo", &mut splash.logo_position, &mut splash.logo_size);
    }
    ui.add_space(theme::SPACE);
    theme::group_title(ui, "Logo of the Engine");
    checkbox(ui, "Show", &mut splash.show_engine_logo);
    if splash.show_engine_logo {
        let position = &mut splash.engine_logo_position;
        placement(ui, "engine", position, &mut splash.engine_logo_size);
    }
}

fn placement(ui: &mut Ui, id: &str, position: &mut LogoPosition, size: &mut f32) {
    property(ui, "Position", |ui| {
        let cell = vec2(22.0, 15.0);
        let (rect, _) = ui.allocate_exact_size(cell * 3.0, Sense::hover());
        for (index, place) in LogoPosition::ALL.into_iter().enumerate() {
            let offset = vec2((index % 3) as f32 * cell.x, (index / 3) as f32 * cell.y);
            let cell = Rect::from_min_size(rect.min + offset, cell).shrink(1.0);
            let response = ui.interact(cell, ui.id().with((id, index)), Sense::click());
            let color = if place == *position {
                theme::ACCENT
            } else if response.hovered() {
                theme::TEXT_WEAK
            } else {
                theme::INPUT
            };
            ui.painter().rect_filled(cell, 2.0, color);
            if response.clicked() {
                *position = place;
            }
        }
    });
    let mut percent = *size * 100.0;
    number(ui, "Height (%)", &mut percent, 1.0..=100.0, 0.2);
    *size = percent / 100.0;
}

fn preview(ui: &mut Ui, settings: &SplashSettings, player: &PlayerSettings, scene: &SceneEditor) {
    let logo = scene.assets().texture(settings.logo);
    let version = logo.map(|logo| logo.version);
    let id = Id::new("splash_preview");
    let known = ui.data(|data| data.get_temp::<Preview>(id));
    let mut preview = known
        .filter(|preview| preview.version == version)
        .unwrap_or_else(|| Preview {
            version,
            splash: Splash::new(ui.ctx(), logo.map(|logo| &**logo)).into(),
            started_at: None,
        });

    let width = ui.available_width().min(480.0);
    let ratio = player.window_height as f32 / player.window_width.max(1) as f32;
    let size = vec2(width, width * ratio.clamp(0.2, 1.0));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let now = ui.input(|input| input.time);
    let mut visible = [1.0, 1.0];
    if let Some(start) = preview.started_at {
        match splash::visibility(settings, (now - start) as f32) {
            Some(now) => {
                visible = now;
                ui.ctx().request_repaint();
            }
            None => preview.started_at = None,
        }
    }
    // Stands for the game behind it.
    ui.painter().rect_filled(rect, 0.0, Color32::from_gray(90));
    let name = &player.product_name;
    let painter = ui.painter();
    preview.splash.paint(painter, rect, settings, name, visible);
    let border = Stroke::new(1.0, theme::BORDER);
    painter.rect_stroke(rect, 0.0, border, StrokeKind::Outside);
    let corner = Rect::from_min_size(
        pos2(rect.right() - 28.0, rect.top() + 4.0),
        vec2(24.0, 24.0),
    );
    let mut buttons = ui.new_child(egui::UiBuilder::new().max_rect(corner));
    if theme::icon_button(&mut buttons, icons::PLAY, "Show how it appears").clicked() {
        preview.started_at = Some(now);
        ui.ctx().request_repaint();
    }
    ui.data_mut(|data| data.insert_temp(id, preview));
}
