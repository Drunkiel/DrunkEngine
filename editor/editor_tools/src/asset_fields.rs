//! Fields of the Inspector that refer to assets.

use egui::{
    Align2, Button, FontId, Rect, Response, ScrollArea, Sense, Stroke, StrokeKind, Ui, vec2,
};
use engine_editor::{
    engine_assets::{AssetLibrary, SpriteMode, TextureAsset},
    engine_input::ActionAsset,
    engine_scene::assets::{FontReference, InputActionsReference, SpriteReference},
    theme,
};

use crate::thumbnails::paint_sprite;

/// The name of a sprite as the user knows it: that of the image, too, if it contains
/// several sprites.
fn sprite_name(texture: &TextureAsset, sprite: u32) -> Option<String> {
    let view = texture.sprite(sprite)?;
    Some(match texture.settings.sprite_mode {
        SpriteMode::Multiple if texture.path().is_some() && !view.name.contains(&texture.name) => {
            format!("{} / {}", texture.name, view.name)
        }
        _ => view.name.to_owned(),
    })
}

/// A field for a sprite, which can be chosen from a list or dropped on it. Returns the
/// new sprite if the user changed it.
pub fn sprite_field(
    ui: &mut Ui,
    assets: &AssetLibrary,
    current: SpriteReference,
    mixed: bool,
) -> Option<SpriteReference> {
    let texture = assets.texture(current.texture);
    let name = texture.and_then(|texture| sprite_name(texture, current.sprite));
    let text = match name {
        _ if mixed => theme::MIXED.to_owned(),
        Some(name) => name,
        None if current.is_none() => "None (Sprite)".to_owned(),
        None => "Missing (Sprite)".to_owned(),
    };
    let mut result = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let side = ui.spacing().interact_size.y;
        let (icon, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
        if let Some(texture) = texture.filter(|_| !mixed)
            && let Some(sprite) = texture.sprite(current.sprite)
        {
            paint_sprite(ui.painter(), icon, texture, &sprite);
        }
        let response = picker_button(ui, &text, |ui, search| {
            result = sprite_list(ui, assets, current, mixed, search);
        });
        if let Some(dropped) = dropped::<SpriteReference>(ui, &response) {
            result = Some(dropped);
        }
    });
    result
}

/// Shows whether something can be dropped, and returns it once it is.
fn dropped<T: Copy + Send + Sync + 'static>(ui: &Ui, response: &Response) -> Option<T> {
    response.dnd_hover_payload::<T>()?;
    let stroke = Stroke::new(1.5, theme::SELECTION_OUTLINE);
    ui.painter()
        .rect_stroke(response.rect, 2.0, stroke, StrokeKind::Inside);
    response.dnd_release_payload::<T>().map(|payload| *payload)
}

/// A button that opens a list with a field for searching.
pub fn picker_button(ui: &mut Ui, text: &str, contents: impl FnOnce(&mut Ui, &str)) -> Response {
    let button = Button::new(text)
        .fill(theme::INPUT)
        .truncate()
        .min_size(vec2(ui.available_width(), 0.0));
    let (response, _) = egui::containers::menu::MenuButton::from_button(button)
        .config(
            egui::containers::menu::MenuConfig::new()
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
        )
        .ui(ui, |ui| {
            theme::style_menu(ui);
            ui.set_width(260.0);
            let id = ui.id().with("search");
            let mut search = ui.data(|data| data.get_temp::<String>(id).unwrap_or_default());
            let field = egui::TextEdit::singleline(&mut search)
                .hint_text("Search")
                .desired_width(f32::INFINITY);
            let field = ui.add(field);
            // Typing works as soon as the list opens, which begins with this pass.
            if ui.is_sizing_pass() {
                field.request_focus();
            }
            if field.changed() {
                ui.data_mut(|data| data.insert_temp(id, search.clone()));
            }
            contents(ui, &search.to_lowercase());
        });
    response
}

fn sprite_list(
    ui: &mut Ui,
    assets: &AssetLibrary,
    current: SpriteReference,
    mixed: bool,
    search: &str,
) -> Option<SpriteReference> {
    const ROW_HEIGHT: f32 = 30.0;
    let mut sprites = Vec::new();
    // Those of the project are more likely to be wanted than those of the engine.
    let mut textures = assets.textures();
    textures.sort_by_key(|texture| texture.path().is_none());
    for texture in textures {
        for sprite in texture.sprite_ids() {
            if let Some(name) = sprite_name(texture, sprite)
                && name.to_lowercase().contains(search)
            {
                sprites.push((texture, sprite, name));
            }
        }
    }
    let mut result = None;
    if theme::menu_item(ui, "None", current.is_none() && !mixed).clicked() {
        result = Some(SpriteReference::default());
        ui.close();
    }
    ScrollArea::vertical().max_height(300.0).show_rows(
        ui,
        ROW_HEIGHT,
        sprites.len(),
        |ui, rows| {
            for (texture, sprite, name) in &sprites[rows] {
                let reference = SpriteReference {
                    texture: texture.id,
                    sprite: *sprite,
                };
                let size = vec2(ui.available_width(), ROW_HEIGHT);
                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                let painter = ui.painter_at(rect);
                if response.hovered() || (reference == current && !mixed) {
                    painter.rect_filled(rect, 2.0, theme::HIGHLIGHT);
                }
                let icon = Rect::from_min_size(rect.min, vec2(ROW_HEIGHT, ROW_HEIGHT)).shrink(3.0);
                if let Some(view) = texture.sprite(*sprite) {
                    paint_sprite(&painter, icon, texture, &view);
                }
                painter.text(
                    icon.right_center() + vec2(8.0, 0.0),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::proportional(12.0),
                    theme::TEXT_STRONG,
                );
                if response.clicked() {
                    result = Some(reference);
                    ui.close();
                }
            }
        },
    );
    if assets
        .textures()
        .iter()
        .all(|texture| texture.path().is_none())
    {
        ui.weak("Put PNG or JPG files into the Assets folder to use them.");
    }
    result
}

/// A field for a font. Returns the new font if the user changed it.
pub fn font_field(
    ui: &mut Ui,
    assets: &AssetLibrary,
    current: FontReference,
    mixed: bool,
) -> Option<FontReference> {
    let text = match assets.font(current.0) {
        _ if mixed => theme::MIXED,
        Some(font) if font.id == current.0 => &font.name,
        _ => "Missing (Font)",
    };
    let mut result = None;
    picker_button(ui, text, |ui, search| {
        for font in assets.fonts() {
            if font.name.to_lowercase().contains(search)
                && theme::menu_item(ui, &font.name, font.id == current.0 && !mixed).clicked()
            {
                result = Some(FontReference(font.id));
                ui.close();
            }
        }
    });
    result
}

/// A field for a file with input actions. Returns the new file if the user changed it.
pub fn input_actions_field(
    ui: &mut Ui,
    assets: &AssetLibrary,
    current: InputActionsReference,
    mixed: bool,
) -> Option<InputActionsReference> {
    let text = match assets.input_actions(current.0) {
        _ if mixed => theme::MIXED,
        Some(asset) => &asset.name,
        None if current.0 == 0 => "None (Input Actions)",
        None => "Missing (Input Actions)",
    };
    let mut result = None;
    let response = picker_button(ui, text, |ui, search| {
        if theme::menu_item(ui, "None", current.0 == 0 && !mixed).clicked() {
            result = Some(InputActionsReference::default());
            ui.close();
        }
        for asset in assets.all_input_actions() {
            if asset.name.to_lowercase().contains(search)
                && theme::menu_item(ui, &asset.name, asset.id == current.0 && !mixed).clicked()
            {
                result = Some(InputActionsReference(asset.id));
                ui.close();
            }
        }
        input_actions_hint(ui, assets);
    });
    dropped(ui, &response).or(result)
}

fn input_actions_hint(ui: &mut Ui, assets: &AssetLibrary) {
    if assets.all_input_actions().is_empty() {
        ui.weak("Create a file with input actions in the Project window first.");
    }
}

/// A field for one action of a file, by the id of the file and of the action. Returns the
/// new one if the user changed it; `None` in it stands for no action.
pub fn input_action_field(
    ui: &mut Ui,
    assets: &AssetLibrary,
    current: Option<(u64, &str)>,
    mixed: bool,
) -> Option<Option<(u64, String)>> {
    let find = |(asset, action): (u64, &str)| {
        let file = assets.input_actions(asset)?;
        let content = ActionAsset::parse(&file.text).ok()?;
        content.maps.iter().find_map(|map| {
            let action = map.actions.iter().find(|a| a.id == action)?;
            Some(format!("{}: {}/{}", file.name, map.name, action.name))
        })
    };
    let text = match current {
        _ if mixed => theme::MIXED.to_owned(),
        None => "None (Input Action)".to_owned(),
        Some(current) => find(current).unwrap_or_else(|| "Missing (Input Action)".to_owned()),
    };
    let mut result = None;
    picker_button(ui, &text, |ui, search| {
        if theme::menu_item(ui, "None", current.is_none() && !mixed).clicked() {
            result = Some(None);
            ui.close();
        }
        ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            for file in assets.all_input_actions() {
                let Ok(content) = ActionAsset::parse(&file.text) else {
                    continue;
                };
                for map in &content.maps {
                    for action in &map.actions {
                        let name = format!("{}: {}/{}", file.name, map.name, action.name);
                        let is_current = current == Some((file.id, action.id.as_str())) && !mixed;
                        if name.to_lowercase().contains(search)
                            && theme::menu_item(ui, &name, is_current).clicked()
                        {
                            result = Some(Some((file.id, action.id.clone())));
                            ui.close();
                        }
                    }
                }
            }
        });
        input_actions_hint(ui, assets);
    });
    result
}
