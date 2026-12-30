//! Materials in the Inspector.

use std::path::Path;

use egui::{ScrollArea, Slider, Ui};
use engine_editor::{
    EditorContext,
    engine_assets::{MaterialData, Shader, SurfaceMode, TextureReference},
    engine_scene::{components::Color, engine_assets::AssetLibrary, render::RenderMaterial},
    theme::{self, icons, kind},
};

use crate::{
    asset_fields,
    preview::{self, Preview},
    reflect_ui,
    texture_ui::choice,
};

/// Shows and changes a file with a material. Changes can be seen at once, and are written
/// when the user releases the mouse button.
#[derive(Default)]
pub struct MaterialInspector {
    preview: Preview,
    has_changes: bool,
}

impl MaterialInspector {
    pub fn show(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>, path: &Path) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        theme::item_header(ui, icons::MATERIAL, kind::THREE_D, &name);
        let assets = ctx.scene().assets().clone();
        let Some(material) = assets.material_at(path) else {
            ui.weak("The file cannot be read. The Console says why.");
            return;
        };
        // Above the properties, so that it stays visible while they change.
        let shown = RenderMaterial::new(material.clone(), &assets);
        let (contents, sphere) = preview::ball(ctx, shown);
        self.preview.show(ui, ctx, contents, sphere);
        ui.add_space(theme::SPACE);
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut data = material.data.clone();
                properties(ui, &assets, &mut data);
                if data != material.data {
                    ctx.scene_mut().set_material(path, data);
                    self.has_changes = true;
                }
            });
        let is_changing = ui.input(|input| input.pointer.any_down());
        if self.has_changes && !is_changing {
            self.has_changes = false;
            if let Err(error) = ctx.scene_mut().save_material(path) {
                log::error!("{error}");
            }
        }
    }
}

const SHADERS: [(Shader, &str); 2] = [
    (Shader::Standard, "Standard"),
    (Shader::Unlit, "Unlit (without light)"),
];
const SURFACES: [(SurfaceMode, &str); 3] = [
    (SurfaceMode::Opaque, "Opaque"),
    (SurfaceMode::Cutout, "Cutout (holes)"),
    (SurfaceMode::Transparent, "Transparent"),
];

fn properties(ui: &mut Ui, assets: &AssetLibrary, data: &mut MaterialData) {
    choice(ui, "Shader", &mut data.shader, &SHADERS);
    choice(ui, "Surface", &mut data.surface, &SURFACES);
    if data.surface == SurfaceMode::Cutout {
        part(ui, "Alpha Cutoff", &mut data.alpha_cutoff);
    }
    reflect_ui::bool_row(ui, "Double Sided", &mut data.double_sided, false);

    theme::group_title(ui, "Surface");
    let [r, g, b, a] = &mut data.color;
    let mut color = Color::new(*r, *g, *b).with_alpha(*a);
    let has_alpha = data.surface != SurfaceMode::Opaque;
    if reflect_ui::color_row(ui, "Color", &mut color, has_alpha, false) {
        [*r, *g, *b, *a] = [color.r, color.g, color.b, color.a];
    }
    map(ui, assets, "Color Map", &mut data.color_map, "");
    if data.shader == Shader::Standard {
        part(ui, "Metallic", &mut data.metallic);
        let hint = "Multiplies Metallic. The blue channel of the image counts, so gray images \
                    and images with several maps in one both work.";
        map(ui, assets, "Metallic Map", &mut data.metallic_map, hint);
        part(ui, "Smoothness", &mut data.smoothness);
        let hint = "The green channel of the image counts. White is rough. With Smoothness 0, \
                    the surface is exactly as rough as in the image.";
        map(ui, assets, "Roughness Map", &mut data.roughness_map, hint);
        let hint = "Small bumps. Y has to point up, as in OpenGL.";
        map(ui, assets, "Normal Map", &mut data.normal_map, hint);
        if !data.normal_map.is_none() {
            let range = Some(&(0.0..=10.0));
            let strength = &mut data.normal_strength;
            reflect_ui::number_row(ui, "Normal Strength", strength, range, 0.01, false);
        }
        let hint = "Dark where little light from the sky arrives. The red channel counts.";
        map(ui, assets, "Occlusion Map", &mut data.occlusion_map, hint);
        if !data.occlusion_map.is_none() {
            part(ui, "Occlusion Strength", &mut data.occlusion_strength);
        }
    }

    theme::group_title(ui, "Emission");
    let [r, g, b] = data.emission;
    let mut color = Color::new(r, g, b);
    if reflect_ui::color_row(ui, "Color", &mut color, false, false) {
        data.emission = [color.r, color.g, color.b];
    }
    let range = Some(&(0.0..=1000.0));
    let intensity = &mut data.emission_intensity;
    reflect_ui::number_row(ui, "Intensity", intensity, range, 0.02, false);
    let hint = "Multiplies the color, so that has to be brighter than black.";
    map(ui, assets, "Emission Map", &mut data.emission_map, hint);

    theme::group_title(ui, "Maps");
    reflect_ui::vector(ui, "Tiling", &mut data.tiling, 0.02);
    reflect_ui::vector(ui, "Offset", &mut data.offset, 0.01);
}

/// A number from 0 to 1.
fn part(ui: &mut Ui, label: &str, value: &mut f32) {
    const NUMBER_WIDTH: f32 = 48.0;
    theme::property(ui, label, |ui| {
        let spacing = ui.spacing_mut();
        spacing.interact_size.x = NUMBER_WIDTH;
        let gap = spacing.item_spacing.x;
        ui.spacing_mut().slider_width = (ui.available_width() - NUMBER_WIDTH - gap).max(20.0);
        ui.add(Slider::new(value, 0.0..=1.0).max_decimals(2));
    });
}

fn map(
    ui: &mut Ui,
    assets: &AssetLibrary,
    label: &str,
    texture: &mut TextureReference,
    hint: &str,
) {
    let response = ui.scope(|ui| {
        theme::property(ui, label, |ui| {
            if let Some(chosen) = asset_fields::texture_field(ui, assets, *texture, false) {
                *texture = chosen;
            }
        });
    });
    if !hint.is_empty() {
        response.response.on_hover_text(hint);
    }
}
