//! Import settings of images in the Inspector.

use std::path::Path;

use egui::{ComboBox, Label, RichText, Sense, Ui, vec2};
use engine_editor::{
    EditorContext,
    engine_assets::{Border, Filter, SpriteMode, TextureAsset, TextureSettings},
    theme,
};

use crate::{
    SPRITE_EDITOR_ID, reflect_ui,
    thumbnails::{paint_checkerboard, paint_texture},
};

/// Changes have an effect only once the user applies them, because every change loads the
/// image again.
#[derive(Default)]
pub struct TextureInspector {
    /// The version of the image that the settings were read from.
    version: u64,
    settings: TextureSettings,
}

impl TextureInspector {
    pub fn show(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>, path: &Path) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        ui.label(RichText::new(name).strong());
        let Some(texture) = ctx.scene().assets().texture_at(path).cloned() else {
            return;
        };
        ui.separator();
        if self.version != texture.version {
            self.version = texture.version;
            self.settings = texture.settings.clone();
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| self.contents(ui, ctx, path, &texture));
    }

    fn contents(
        &mut self,
        ui: &mut Ui,
        ctx: &mut EditorContext<'_>,
        path: &Path,
        texture: &TextureAsset,
    ) {
        let settings = &mut self.settings;
        choice(ui, "Sprite Mode", &mut settings.sprite_mode, &SPRITE_MODES);
        reflect_ui::number_row(
            ui,
            "Pixels Per Unit",
            &mut settings.pixels_per_unit,
            Some(&(0.01..=100_000.0)),
            0.5,
            false,
        );
        choice(ui, "Filter Mode", &mut settings.filter, &FILTERS);
        if settings.sprite_mode == SpriteMode::Single {
            pivot_rows(ui, &mut settings.pivot);
            border_rows(ui, &mut settings.border);
        }
        theme::property(ui, "", |ui| {
            if ui.button("Open Sprite Editor").clicked() {
                ctx.open_window(SPRITE_EDITOR_ID);
            }
        });
        ui.add_space(6.0);
        let is_changed = self.settings != texture.settings;
        ui.add_enabled_ui(is_changed, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Apply").clicked() {
                    let settings = self.settings.clone();
                    if let Err(error) = ctx.scene_mut().set_texture_settings(path, settings) {
                        log::error!("{error}");
                    }
                }
                if ui.button("Revert").clicked() {
                    self.settings = texture.settings.clone();
                }
            });
        });
        ui.separator();
        let side = ui.available_width().min(320.0);
        let [width, height] = texture.size.map(|side| side as f32);
        let size = vec2(side, side * (height / width).clamp(0.2, 1.0));
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        paint_checkerboard(ui.painter(), rect);
        paint_texture(ui.painter(), rect, texture);
        ui.add(Label::new(
            RichText::new(format!("{} x {} pixels", texture.size[0], texture.size[1])).weak(),
        ));
    }
}

pub const SPRITE_MODES: [(SpriteMode, &str); 2] = [
    (SpriteMode::Single, "Single"),
    (SpriteMode::Multiple, "Multiple"),
];
const FILTERS: [(Filter, &str); 2] = [
    (Filter::Point, "Point (sharp pixels)"),
    (Filter::Bilinear, "Bilinear (smooth)"),
];

pub fn choice<T: Copy + PartialEq>(ui: &mut Ui, label: &str, value: &mut T, options: &[(T, &str)]) {
    theme::property(ui, label, |ui| {
        let current = options.iter().find(|(option, _)| option == value);
        ComboBox::from_id_salt(label)
            .selected_text(current.map_or("", |(_, name)| name))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for (option, name) in options {
                    ui.selectable_value(value, *option, *name);
                }
            });
    });
}

pub fn pivot_rows(ui: &mut Ui, pivot: &mut [f32; 2]) {
    const PIVOTS: [([f32; 2], &str); 9] = [
        ([0.5, 0.5], "Center"),
        ([0.0, 1.0], "Top Left"),
        ([0.5, 1.0], "Top"),
        ([1.0, 1.0], "Top Right"),
        ([0.0, 0.5], "Left"),
        ([1.0, 0.5], "Right"),
        ([0.0, 0.0], "Bottom Left"),
        ([0.5, 0.0], "Bottom"),
        ([1.0, 0.0], "Bottom Right"),
    ];
    theme::property(ui, "Pivot", |ui| {
        let current = PIVOTS.iter().find(|(place, _)| place == pivot);
        ComboBox::from_id_salt("pivot")
            .selected_text(current.map_or("Custom", |(_, name)| name))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for (place, name) in PIVOTS {
                    ui.selectable_value(pivot, place, name);
                }
            });
    });
    reflect_ui::vector(ui, "", pivot, 0.01);
}

pub fn border_rows(ui: &mut Ui, border: &mut Border) {
    let mut values = [border.left, border.right, border.top, border.bottom].map(|v| v as f32);
    let [left, right, top, bottom] = &mut values;
    let mut row = |label, names, a: &mut f32, b: &mut f32| {
        let mut pair = [*a, *b];
        let changed = reflect_ui::numbers_row(ui, label, names, 40.0, &mut pair, 0.2, [false; 2]);
        [*a, *b] = pair;
        changed.contains(&true)
    };
    let changed = row("Border", ["Left", "Right"], left, right);
    if row("", ["Top", "Bottom"], top, bottom) || changed {
        let [left, right, top, bottom] = values.map(|v| v.max(0.0).round() as u32);
        *border = Border {
            left,
            right,
            top,
            bottom,
        };
    }
}
