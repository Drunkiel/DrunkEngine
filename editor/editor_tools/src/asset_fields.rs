//! Fields of the Inspector that refer to assets.

use egui::{
    Align2, Color32, FontId, Id, Rect, Response, ScrollArea, Sense, Stroke, StrokeKind, Ui, vec2,
};
use engine_editor::{
    engine_assets::{
        AssetId, AssetLibrary, ModelAsset, SpriteMode, TextureAsset, TextureReference,
        animation::{AnimationType, ClipReference},
        mesh::PrimitiveMesh,
    },
    engine_input::ActionAsset,
    engine_scene::assets::{
        AvatarReference, ControllerReference, FontReference, ImageReference, InputActionsReference,
        MaterialReference, MeshReference, SpriteReference,
    },
    engine_scene::audio::AudioClipReference,
    theme::{
        self,
        icons::{self, Icon},
        kind,
    },
};

use crate::thumbnails::{paint_sprite, paint_texture};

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
        let response = picker_button(ui, (icons::IMAGE, kind::TWO_D), &text, |ui, search| {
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
        .rect_stroke(response.rect, theme::CORNER, stroke, StrokeKind::Inside);
    released(response)
}

/// A button that opens a list with a field for searching.
pub fn picker_button(
    ui: &mut Ui,
    (icon, color): (Icon, Color32),
    text: &str,
    contents: impl FnOnce(&mut Ui, &str),
) -> Response {
    let button = theme::reference_button(ui, text);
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
            let field = theme::search_field(ui, &mut search, "Search");
            // Typing works as soon as the list opens, which begins with this pass.
            if ui.is_sizing_pass() {
                field.request_focus();
            }
            if field.changed() {
                ui.data_mut(|data| data.insert_temp(id, search.clone()));
            }
            contents(ui, &search.to_lowercase());
        });
    theme::reference_icon(ui, &response, icon, color);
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
                    painter.rect_filled(rect, theme::CORNER, theme::HIGHLIGHT);
                }
                let icon = Rect::from_min_size(rect.min, vec2(ROW_HEIGHT, ROW_HEIGHT)).shrink(3.0);
                if let Some(view) = texture.sprite(*sprite) {
                    paint_sprite(&painter, icon, texture, &view);
                }
                painter.text(
                    icon.right_center() + vec2(8.0, 0.0),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::proportional(theme::TEXT_SIZE),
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
    picker_button(ui, (icons::FONT, kind::NEUTRAL), text, |ui, search| {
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
    let response = picker_button(ui, (icons::INPUT, kind::INPUT), text, |ui, search| {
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
    picker_button(ui, (icons::INPUT, kind::INPUT), &text, |ui, search| {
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

/// What the user drops on a response, if it is a `T`. Unlike in egui, everything else stays
/// where it is, so that several kinds can be tried one after another.
pub fn released<T: Copy + Send + Sync + 'static>(response: &Response) -> Option<T> {
    response.dnd_hover_payload::<T>()?;
    response.dnd_release_payload::<T>().map(|payload| *payload)
}

/// A model that is dragged from the Project window.
#[derive(Clone, Copy, Debug)]
pub struct DraggedModel(pub AssetId);

/// A field for an image, or one inside of a model. Returns the new image if the user
/// changed it.
pub fn texture_field(
    ui: &mut Ui,
    assets: &AssetLibrary,
    current: TextureReference,
    mixed: bool,
) -> Option<TextureReference> {
    let texture = assets.material_texture(current).filter(|_| !mixed);
    let text = match texture {
        _ if mixed => theme::MIXED,
        Some(texture) => &texture.name,
        None if current.is_none() => "None (Image)",
        None => "Missing (Image)",
    };
    let mut result = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if let Some(texture) = texture {
            let side = ui.spacing().interact_size.y;
            let (icon, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
            paint_texture(ui.painter(), icon, texture);
        }
        let response = picker_button(ui, (icons::IMAGE, kind::TWO_D), text, |ui, search| {
            if theme::menu_item(ui, "None", current.is_none() && !mixed).clicked() {
                result = Some(TextureReference::default());
                ui.close();
            }
            let mut textures = assets.textures();
            textures.retain(|texture| {
                texture.path().is_some() && texture.name.to_lowercase().contains(search)
            });
            ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                for texture in &textures {
                    let is_current = current.asset == texture.id && !mixed;
                    if theme::menu_item(ui, &texture.name, is_current).clicked() {
                        result = Some(texture.id.into());
                        ui.close();
                    }
                }
            });
            if textures.is_empty() && search.is_empty() {
                ui.weak("Put images into the Assets folder to use them.");
            }
        });
        // Images can be sprites too, which is what the Project window offers.
        if let Some(dropped) = dropped::<SpriteReference>(ui, &response) {
            result = Some(dropped.texture.into());
        }
    });
    result
}

/// Like [`texture_field`], for components.
pub fn image_field(
    ui: &mut Ui,
    assets: &AssetLibrary,
    current: ImageReference,
    mixed: bool,
) -> Option<ImageReference> {
    let chosen = texture_field(ui, assets, current.0.into(), mixed)?;
    Some(ImageReference(chosen.asset))
}

/// A field for a mesh of the engine or in a model. Returns the new mesh if the user
/// changed it.
pub fn mesh_field(
    ui: &mut Ui,
    assets: &AssetLibrary,
    current: MeshReference,
    mixed: bool,
) -> Option<MeshReference> {
    let text = match current.get(assets) {
        _ if mixed => theme::MIXED,
        Some(mesh) => &mesh.name,
        None if current == MeshReference::NONE => "None (Mesh)",
        None => "Missing (Mesh)",
    };
    let mut result = None;
    let colored = (icons::MESH, kind::THREE_D);
    let response = picker_button(ui, colored, text, |ui, search| {
        let mut item = |ui: &mut Ui, name: &str, mesh: MeshReference| {
            if name.to_lowercase().contains(search)
                && theme::menu_item(ui, name, mesh == current && !mixed).clicked()
            {
                result = Some(mesh);
                ui.close();
            }
        };
        ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            for mesh in PrimitiveMesh::ALL {
                item(ui, mesh.name(), mesh.into());
            }
            for model in assets.models() {
                let Some(data) = model.loaded() else {
                    // Reading all files at once could take long.
                    let name = format!("{}...", model.name);
                    if name.to_lowercase().contains(search) {
                        let button = theme::menu_item(ui, &name, false);
                        if button
                            .on_hover_text("Show the meshes in this model")
                            .clicked()
                        {
                            // Failures are in the log.
                            let _ = model.data();
                        }
                    }
                    continue;
                };
                for mesh in &data.meshes {
                    let name = format!("{} / {}", model.name, mesh.asset.name);
                    let reference = MeshReference {
                        asset: model.id,
                        mesh: mesh.id,
                    };
                    item(ui, &name, reference);
                }
            }
        });
    });
    let model = dropped::<DraggedModel>(ui, &response);
    let model = model.and_then(|model| {
        let mesh = assets.model(model.0)?.data().ok()?.meshes.first()?;
        Some(MeshReference {
            asset: model.0,
            mesh: mesh.id,
        })
    });
    model.or(result)
}

/// A field for a model, by its id. Returns the new one if the user changed it; 0 stands for
/// none.
pub fn model_field(
    ui: &mut Ui,
    assets: &AssetLibrary,
    current: AssetId,
    mixed: bool,
) -> Option<AssetId> {
    model_field_or(ui, assets, current, mixed, "None (Model)")
}

/// `none` is shown without a model.
pub fn model_field_or(
    ui: &mut Ui,
    assets: &AssetLibrary,
    current: AssetId,
    mixed: bool,
    none: &str,
) -> Option<AssetId> {
    let text = match assets.model(current) {
        _ if mixed => theme::MIXED,
        Some(model) => &model.name,
        None if current == 0 => none,
        None => "Missing (Model)",
    };
    let mut result = None;
    let colored = (icons::MODEL, kind::THREE_D);
    let response = picker_button(ui, colored, text, |ui, search| {
        let title = none.split(" (").next().unwrap_or(none);
        if theme::menu_item(ui, title, current == 0 && !mixed).clicked() {
            result = Some(0);
            ui.close();
        }
        ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            for model in assets.models() {
                if model.name.to_lowercase().contains(search)
                    && theme::menu_item(ui, &model.name, model.id == current && !mixed).clicked()
                {
                    result = Some(model.id);
                    ui.close();
                }
            }
        });
    });
    let dropped = dropped::<DraggedModel>(ui, &response);
    dropped.map(|model| model.0).or(result)
}

/// A prefab that is dragged from the Project window.
#[derive(Clone, Copy, Debug)]
pub struct DraggedPrefab(pub AssetId);

/// Like [`model_field`], for a prefab.
pub fn prefab_field(
    ui: &mut Ui,
    assets: &AssetLibrary,
    current: AssetId,
    mixed: bool,
) -> Option<AssetId> {
    let text = match assets.prefab(current) {
        _ if mixed => theme::MIXED,
        Some(prefab) => &prefab.name,
        None if current == 0 => "None (Prefab)",
        None => "Missing (Prefab)",
    };
    let mut result = None;
    let colored = (icons::PREFAB, kind::PREFAB);
    let response = picker_button(ui, colored, text, |ui, search| {
        if theme::menu_item(ui, "None", current == 0 && !mixed).clicked() {
            result = Some(0);
            ui.close();
        }
        let prefabs = assets.prefabs();
        ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            for prefab in &prefabs {
                if prefab.name.to_lowercase().contains(search)
                    && theme::menu_item(ui, &prefab.name, prefab.id == current && !mixed).clicked()
                {
                    result = Some(prefab.id);
                    ui.close();
                }
            }
        });
        if prefabs.is_empty() {
            ui.weak("Drag an object from the Hierarchy to the Project window to make one.");
        }
    });
    let dropped = dropped::<DraggedPrefab>(ui, &response);
    dropped.map(|prefab| prefab.0).or(result)
}

/// A clip that is dragged from the Project window.
#[derive(Clone, Copy, Debug)]
pub struct DraggedClip(pub ClipReference);

/// A sound that is dragged from the Project window.
#[derive(Clone, Copy)]
pub struct DraggedSound(pub AssetId);

/// A controller that is dragged from the Project window.
#[derive(Clone, Copy, Debug)]
pub struct DraggedController(pub AssetId);

/// Everything that is dragged together from the Project window. What is below the pointer is
/// also dragged on its own, for places that take only one thing.
#[derive(Clone, Debug, Default)]
pub struct DraggedGroup {
    pub sprites: Vec<SpriteReference>,
    pub clips: Vec<ClipReference>,
    pub prefabs: Vec<AssetId>,
    pub models: Vec<AssetId>,
}

impl DraggedGroup {
    fn id() -> Id {
        Id::new("dragged_group")
    }

    /// Call when dragging starts.
    pub fn store(self, ui: &Ui) {
        ui.data_mut(|data| data.insert_temp(Self::id(), self));
    }

    /// `first` and what is dragged together with it, for one of the lists.
    pub fn with<T: Copy + PartialEq>(ui: &Ui, first: T, list: fn(&Self) -> &Vec<T>) -> Vec<T> {
        let group = ui.data(|data| data.get_temp::<Self>(Self::id()));
        match group {
            Some(group) if list(&group).contains(&first) => list(&group).clone(),
            _ => vec![first],
        }
    }
}

/// The name of a clip as the user knows it: that of its model, too.
pub fn clip_name(assets: &AssetLibrary, clip: ClipReference) -> Option<String> {
    let asset = assets.clip(clip)?;
    Some(match assets.model(clip.asset) {
        Some(model) => format!("{} / {}", model.name, asset.name),
        None => asset.name.clone(),
    })
}

/// A field for an animation clip. Returns the new clip if the user changed it.
pub fn clip_field(
    ui: &mut Ui,
    assets: &AssetLibrary,
    current: ClipReference,
) -> Option<ClipReference> {
    let text = match clip_name(assets, current) {
        Some(name) => name,
        None if current.is_none() => "None (Animation Clip)".to_owned(),
        None => "Missing (Animation Clip)".to_owned(),
    };
    let mut result = None;
    let response = picker_button(ui, (icons::CLIP, kind::ANIMATION), &text, |ui, search| {
        if theme::menu_item(ui, "None", current.is_none()).clicked() {
            result = Some(ClipReference::default());
            ui.close();
        }
        let clips = assets.all_clips(true);
        ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            for (clip, _) in &clips {
                let name = clip_name(assets, *clip).unwrap_or_default();
                if name.to_lowercase().contains(search)
                    && theme::menu_item(ui, &name, *clip == current).clicked()
                {
                    result = Some(*clip);
                    ui.close();
                }
            }
        });
        if clips.is_empty() {
            ui.weak("Create a clip in the Animation window, or import a model with animations.");
        }
    });
    let dropped = dropped::<DraggedClip>(ui, &response);
    dropped.map(|clip| clip.0).or(result)
}

/// Like [`model_field`], for a sound.
pub fn audio_field(
    ui: &mut Ui,
    assets: &AssetLibrary,
    current: AudioClipReference,
    mixed: bool,
) -> Option<AudioClipReference> {
    let text = match assets.audio(current.0) {
        _ if mixed => theme::MIXED,
        Some(sound) => &sound.name,
        None if current.0 == 0 => "None (Audio Clip)",
        None => "Missing (Audio Clip)",
    };
    let mut result = None;
    let colored = (icons::SOUND, kind::SOUND);
    let response = picker_button(ui, colored, text, |ui, search| {
        if theme::menu_item(ui, "None", current.0 == 0 && !mixed).clicked() {
            result = Some(0);
            ui.close();
        }
        let sounds = assets.sounds();
        ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            for sound in &sounds {
                let is_current = sound.id == current.0 && !mixed;
                if sound.name.to_lowercase().contains(search)
                    && theme::menu_item(ui, &sound.name, is_current).clicked()
                {
                    result = Some(sound.id);
                    ui.close();
                }
            }
        });
        if sounds.is_empty() {
            ui.weak("Copy a WAV, OGG, MP3 or FLAC file into the Assets folder first.");
        }
    });
    let dropped = dropped::<DraggedSound>(ui, &response);
    dropped.map(|c| c.0).or(result).map(AudioClipReference)
}

/// Like [`model_field`], for an animator controller.
pub fn controller_field(
    ui: &mut Ui,
    assets: &AssetLibrary,
    current: ControllerReference,
    mixed: bool,
) -> Option<ControllerReference> {
    let text = match assets.controller(current.0) {
        _ if mixed => theme::MIXED,
        Some(controller) => &controller.name,
        None if current.0 == 0 => "None (Animator Controller)",
        None => "Missing (Animator Controller)",
    };
    let mut result = None;
    let colored = (icons::ANIMATOR, kind::ANIMATION);
    let response = picker_button(ui, colored, text, |ui, search| {
        if theme::menu_item(ui, "None", current.0 == 0 && !mixed).clicked() {
            result = Some(0);
            ui.close();
        }
        let controllers = assets.controllers();
        ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            for controller in &controllers {
                let is_current = controller.id == current.0 && !mixed;
                if controller.name.to_lowercase().contains(search)
                    && theme::menu_item(ui, &controller.name, is_current).clicked()
                {
                    result = Some(controller.id);
                    ui.close();
                }
            }
        });
        if controllers.is_empty() {
            ui.weak("Create a controller in the Project window first.");
        }
    });
    let dropped = dropped::<DraggedController>(ui, &response);
    dropped.map(|c| c.0).or(result).map(ControllerReference)
}

/// Like [`model_field`], for the avatar of a model that is a person.
pub fn avatar_field(
    ui: &mut Ui,
    assets: &AssetLibrary,
    current: AvatarReference,
    mixed: bool,
) -> Option<AvatarReference> {
    let text = match assets.model(current.0) {
        _ if mixed => theme::MIXED.to_owned(),
        Some(model) if assets.avatar(model.id).is_none() => {
            format!("{} (not a Humanoid)", model.name)
        }
        Some(model) => format!("{} (Avatar)", model.name),
        None if current.0 == 0 => "None (Avatar)".to_owned(),
        None => "Missing (Avatar)".to_owned(),
    };
    let is_person = |model: &ModelAsset| model.settings.animation_type == AnimationType::Humanoid;
    let mut result = None;
    let colored = (icons::BONES, kind::THREE_D);
    let response = picker_button(ui, colored, &text, |ui, search| {
        if theme::menu_item(ui, "None", current.0 == 0 && !mixed).clicked() {
            result = Some(0);
            ui.close();
        }
        let models = assets.models();
        let persons: Vec<_> = models.iter().filter(|model| is_person(model)).collect();
        ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            for model in &persons {
                let is_current = model.id == current.0 && !mixed;
                if model.name.to_lowercase().contains(search)
                    && theme::menu_item(ui, &model.name, is_current).clicked()
                {
                    result = Some(model.id);
                    ui.close();
                }
            }
        });
        if persons.is_empty() {
            ui.weak("Set the Animation Type of a model to Humanoid first.");
        }
    });
    let dropped = dropped::<DraggedModel>(ui, &response);
    let dropped = dropped.filter(|model| assets.model(model.0).is_some_and(|m| is_person(m)));
    dropped.map(|model| model.0).or(result).map(AvatarReference)
}

/// A field for a material. `none` is shown without one. Returns the new material if the
/// user changed it.
pub fn material_field(
    ui: &mut Ui,
    assets: &AssetLibrary,
    current: MaterialReference,
    mixed: bool,
    none: &str,
) -> Option<MaterialReference> {
    let material = assets.material(current.asset, current.material);
    let text = match material {
        _ if mixed => theme::MIXED,
        Some(material) => &material.name,
        None if current.is_none() => none,
        None => "Missing (Material)",
    };
    let color = material.map_or(kind::NEUTRAL, |material| {
        material_color(&material.data).unwrap_or(kind::THREE_D)
    });
    let mut result = None;
    let response = picker_button(ui, (icons::MATERIAL, color), text, |ui, search| {
        if theme::menu_item(ui, none, current.is_none() && !mixed).clicked() {
            result = Some(MaterialReference::default());
            ui.close();
        }
        let materials = assets.materials();
        ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            for (id, material) in &materials {
                if material.name.to_lowercase().contains(search)
                    && theme::menu_item(ui, &material.name, current.asset == *id && !mixed)
                        .clicked()
                {
                    result = Some(MaterialReference {
                        asset: *id,
                        material: 0,
                    });
                    ui.close();
                }
            }
        });
        if materials.is_empty() {
            ui.weak("Create a material in the Project window first.");
        }
    });
    dropped(ui, &response).or(result)
}

/// The color of a material, unless it is too dark to be seen.
pub fn material_color(data: &engine_editor::engine_assets::MaterialData) -> Option<Color32> {
    let [r, g, b, _] = data
        .color
        .map(|channel| (channel.clamp(0.0, 1.0) * 255.0) as u8);
    (r.max(g).max(b) > 60).then_some(Color32::from_rgb(r, g, b))
}
