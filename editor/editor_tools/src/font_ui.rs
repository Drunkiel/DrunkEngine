//! Import settings of fonts in the Inspector.

use std::path::Path;

use egui::Ui;
use engine_editor::{
    EditorContext,
    engine_assets::{AssetId, AssetLibrary, FontSettings},
    theme::{self, icons, kind},
};

use crate::asset_fields::picker_button;

/// Which fonts are used for bold and italic text, and for letters that a font lacks.
pub fn file(ui: &mut Ui, ctx: &mut EditorContext<'_>, path: &Path) {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    theme::item_header(ui, icons::FONT, kind::NEUTRAL, &name);
    let assets = ctx.scene().assets().clone();
    let Some(font) = assets.font_at(path) else {
        ui.weak("The file cannot be used. The console says why.");
        return;
    };
    let mut settings = font.settings.clone();
    theme::group_title(ui, "Styles");
    theme::property(ui, "Bold", |ui| {
        if let Some(chosen) = font_field(ui, &assets, settings.bold, font.id) {
            settings.bold = chosen;
        }
    });
    theme::property(ui, "Italic", |ui| {
        if let Some(chosen) = font_field(ui, &assets, settings.italic, font.id) {
            settings.italic = chosen;
        }
    });
    ui.weak("Without them, letters are made thicker or tilted.");
    ui.add_space(theme::SPACE);
    theme::group_title(ui, "Fallback Fonts");
    fallbacks(ui, &assets, &mut settings, font.id);
    ui.weak("They are searched for letters that this font lacks. Inter is always the last one.");
    if settings != font.settings
        && let Err(error) = ctx.scene_mut().set_font_settings(path, settings)
    {
        log::error!("could not save the settings of the font: {error}");
    }
}

fn fallbacks(ui: &mut Ui, assets: &AssetLibrary, settings: &mut FontSettings, own: AssetId) {
    let mut removed = None;
    for (index, fallback) in settings.fallbacks.iter_mut().enumerate() {
        theme::property(ui, &format!("Font {}", index + 1), |ui| {
            ui.push_id(index, |ui| {
                match font_field(ui, assets, Some(*fallback), own) {
                    Some(Some(chosen)) => *fallback = chosen,
                    Some(None) => removed = Some(index),
                    None => {}
                }
            });
        });
    }
    if let Some(index) = removed {
        settings.fallbacks.remove(index);
    }
    theme::property(ui, "Add", |ui| {
        if let Some(Some(chosen)) = font_field(ui, assets, None, own)
            && !settings.fallbacks.contains(&chosen)
        {
            settings.fallbacks.push(chosen);
        }
    });
}

/// Returns the new font, or none, if the user has changed it.
fn font_field(
    ui: &mut Ui,
    assets: &AssetLibrary,
    current: Option<AssetId>,
    own: AssetId,
) -> Option<Option<AssetId>> {
    let text = match current {
        None => "None (Font)",
        Some(id) if assets.has_font(id) => assets.font(id).map_or("", |font| &font.name),
        Some(_) => "Missing (Font)",
    };
    let mut result = None;
    picker_button(ui, (icons::FONT, kind::NEUTRAL), text, |ui, search| {
        if search.is_empty() && theme::menu_item(ui, "None", current.is_none()).clicked() {
            result = Some(None);
            ui.close();
        }
        for font in assets.fonts().into_iter().filter(|font| font.id != own) {
            if font.name.to_lowercase().contains(search)
                && theme::menu_item(ui, &font.name, current == Some(font.id)).clicked()
            {
                result = Some(Some(font.id));
                ui.close();
            }
        }
    });
    result
}
