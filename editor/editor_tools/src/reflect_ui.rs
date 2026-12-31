//! Controls for values whose type is only known at run time.

use std::{collections::HashSet, ops::RangeInclusive};

use egui::{Align2, ComboBox, DragValue, FontId, Sense, TextEdit, Ui, emath::Numeric, vec2};
use engine_editor::{
    engine_assets::AssetLibrary,
    engine_scene::{
        ObjectReference,
        assets::{
            AvatarReference, ControllerReference, FontReference, ImageReference,
            InputActionsReference, MaterialReference, MeshReference, SpriteReference,
        },
        audio::{AudioClipReference, MixerGroupName},
        bevy_reflect::{
            NamedField, PartialReflect, ReflectMut, ReflectRef, TypeInfo,
            enums::{DynamicEnum, DynamicVariant, VariantInfo},
            structs::Struct,
        },
        components::{Color, WithAlpha},
        glam::{Vec2, Vec3},
        ik::LayerMask,
        sprites::SortingLayerName,
        ui::{EventCalls, Multiline, ShownIf},
    },
    theme,
};

use crate::asset_fields;

/// A field of a component, or one axis of a field with a vector. The name is empty for
/// components that are not structs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FieldPart {
    pub field: String,
    pub axis: Option<usize>,
}

impl FieldPart {
    pub fn new(field: &str, axis: Option<usize>) -> Self {
        Self {
            field: field.to_owned(),
            axis,
        }
    }
}

/// The parts that are not the same in all edited objects.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mixed(HashSet<FieldPart>);

impl Mixed {
    pub fn insert(&mut self, part: FieldPart) {
        self.0.insert(part);
    }

    pub fn contains(&self, field: &str) -> bool {
        self.0.contains(&FieldPart::new(field, None))
    }

    pub fn axes<const N: usize>(&self, field: &str) -> [bool; N] {
        std::array::from_fn(|axis| self.0.contains(&FieldPart::new(field, Some(axis))))
    }

    /// Adds what is different in two components of the same type.
    pub fn compare(&mut self, a: &dyn PartialReflect, b: &dyn PartialReflect) {
        let differs =
            |a: &dyn PartialReflect, b: &dyn PartialReflect| a.reflect_partial_eq(b) != Some(true);
        let (ReflectRef::Struct(a), ReflectRef::Struct(b)) = (a.reflect_ref(), b.reflect_ref())
        else {
            if differs(a, b) {
                self.insert(FieldPart::new("", None));
            }
            return;
        };
        for index in 0..a.field_len() {
            let (Some(name), Some(a), Some(b)) =
                (a.name_at(index), a.field_at(index), b.field_at(index))
            else {
                continue;
            };
            if !differs(a, b) {
                continue;
            }
            match (a.reflect_ref(), b.reflect_ref()) {
                (ReflectRef::Struct(x), ReflectRef::Struct(y)) if is_vector(a) => {
                    for axis in 0..x.field_len() {
                        if let (Some(x), Some(y)) = (x.field_at(axis), y.field_at(axis))
                            && differs(x, y)
                        {
                            self.insert(FieldPart::new(name, Some(axis)));
                        }
                    }
                }
                _ => self.insert(FieldPart::new(name, None)),
            }
        }
    }
}

fn is_vector(value: &dyn PartialReflect) -> bool {
    value.try_downcast_ref::<Vec3>().is_some() || value.try_downcast_ref::<Vec2>().is_some()
}

/// Copies parts of a component to another one of the same type. Returns whether that
/// changed anything.
pub fn copy_parts(
    source: &dyn PartialReflect,
    target: &mut dyn PartialReflect,
    parts: &[FieldPart],
) -> bool {
    let mut changed = false;
    for part in parts {
        changed |= copy_part(source, target, part).is_some();
    }
    changed
}

fn copy_part(
    source: &dyn PartialReflect,
    target: &mut dyn PartialReflect,
    part: &FieldPart,
) -> Option<()> {
    if part.field.is_empty() {
        return target.try_apply(source).ok();
    }
    let ReflectRef::Struct(source) = source.reflect_ref() else {
        return None;
    };
    let ReflectMut::Struct(target) = target.reflect_mut() else {
        return None;
    };
    let (source, target) = (source.field(&part.field)?, target.field_mut(&part.field)?);
    let Some(axis) = part.axis else {
        return target.try_apply(source).ok();
    };
    let ReflectRef::Struct(source) = source.reflect_ref() else {
        return None;
    };
    let ReflectMut::Struct(target) = target.reflect_mut() else {
        return None;
    };
    let source = source.field_at(axis)?;
    target.field_at_mut(axis)?.try_apply(source).ok()
}

/// What fields can refer to.
#[derive(Clone, Copy)]
pub struct Sources<'a> {
    pub assets: &'a AssetLibrary,
    pub sorting_layers: &'a [String],
    pub mixer_groups: &'a [String],
    pub layers: &'a [String],
}

/// Whether another field makes a field useful, see [`ShownIf`].
pub fn is_shown(value: &dyn PartialReflect, field: &str) -> bool {
    let Some(TypeInfo::Struct(info)) = value.get_represented_type_info() else {
        return true;
    };
    let condition = info
        .field(field)
        .and_then(|field| field.get_attribute::<ShownIf>());
    let (Some(ShownIf(other, wanted)), ReflectRef::Struct(value)) =
        (condition, value.reflect_ref())
    else {
        return true;
    };
    let Some(other) = value.field(other) else {
        return true;
    };
    if let Some(value) = other.try_downcast_ref::<bool>() {
        return *value == (*wanted == "true");
    }
    match other.reflect_ref() {
        ReflectRef::Enum(value) => value.variant_name() == *wanted,
        _ => true,
    }
}

/// Adds a row for every field of a struct, except for references to objects and methods that
/// are called, which need the scene. Returns what the user has changed.
pub fn fields(
    ui: &mut Ui,
    value: &mut dyn PartialReflect,
    mixed: &Mixed,
    sources: Sources<'_>,
) -> Vec<FieldPart> {
    let info = match value.get_represented_type_info() {
        Some(TypeInfo::Struct(info)) => info,
        _ => {
            let changed = row(ui, "Value", value, None, mixed.contains(""), sources);
            return changed
                .then(|| FieldPart::new("", None))
                .into_iter()
                .collect();
        }
    };
    let mut changed = Vec::new();
    let hidden: Vec<bool> = info
        .iter()
        .map(|field| !is_shown(value, field.name()) && !mixed.contains(field.name()))
        .collect();
    let ReflectMut::Struct(value) = value.reflect_mut() else {
        return changed;
    };
    let mut index = 0;
    while index < value.field_len() {
        if let Some(label) = axes_label(value, index) {
            axes_row(ui, &label, value, index, mixed, &mut changed);
            index += 3;
            continue;
        }
        if hidden.get(index) == Some(&true) {
            index += 1;
            continue;
        }
        let field = info.field_at(index);
        let name = value.name_at(index).unwrap_or_default().to_owned();
        let label = readable(&name);
        if let Some(value) = value.field_at_mut(index)
            && value.try_downcast_ref::<ObjectReference>().is_none()
            && value.try_downcast_ref::<EventCalls>().is_none()
            // Shown by `model_ui`, which knows what they belong to.
            && value.try_downcast_ref::<Vec<MaterialReference>>().is_none()
            && value.try_downcast_ref::<Vec<ObjectReference>>().is_none()
        {
            ui.push_id(index, |ui| {
                let axes = if let Some(vector) = value.try_downcast_mut::<Vec3>() {
                    vector_row(ui, &label, vector.as_mut(), 0.05, mixed.axes::<3>(&name)).to_vec()
                } else if let Some(vector) = value.try_downcast_mut::<Vec2>() {
                    vector_row(ui, &label, vector.as_mut(), 0.05, mixed.axes::<2>(&name)).to_vec()
                } else {
                    if row(ui, &label, value, field, mixed.contains(&name), sources) {
                        changed.push(FieldPart::new(&name, None));
                    }
                    return;
                };
                changed.extend(changed_axes(&name, &axes));
            });
        }
        index += 1;
    }
    if value.field_len() == 0 {
        ui.weak("No settings");
    }
    changed
}

pub fn changed_axes(field: &str, axes: &[bool]) -> impl Iterator<Item = FieldPart> {
    axes.iter()
        .enumerate()
        .filter(|(_, changed)| **changed)
        .map(move |(axis, _)| FieldPart::new(field, Some(axis)))
}

/// The common name of three `bool` fields such as `lock_x`, `lock_y` and `lock_z`.
fn axes_label(value: &dyn Struct, index: usize) -> Option<String> {
    let name = value.name_at(index)?.strip_suffix("_x")?;
    for (offset, axis) in ["x", "y", "z"].into_iter().enumerate() {
        let field = value.field_at(index + offset)?;
        let axis_name = value.name_at(index + offset)?;
        if field.try_downcast_ref::<bool>().is_none() || axis_name != format!("{name}_{axis}") {
            return None;
        }
    }
    Some(readable(name))
}

/// Three checkboxes in one row.
fn axes_row(
    ui: &mut Ui,
    label: &str,
    value: &mut dyn Struct,
    index: usize,
    mixed: &Mixed,
    changed: &mut Vec<FieldPart>,
) {
    theme::property(ui, label, |ui| {
        for (offset, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
            let name = value.name_at(index + offset).unwrap_or_default().to_owned();
            let field = value.field_at_mut(index + offset);
            if let Some(checked) = field.and_then(|field| field.try_downcast_mut::<bool>())
                && checkbox(ui, checked, axis, mixed.contains(&name))
            {
                changed.push(FieldPart::new(&name, None));
            }
        }
    });
}

pub fn checkbox(ui: &mut Ui, checked: &mut bool, text: &str, mixed: bool) -> bool {
    theme::checkbox(ui, checked, text, mixed).changed()
}

/// Three numbers for the axes of a vector.
pub fn vector<const N: usize>(ui: &mut Ui, label: &str, values: &mut [f32; N], speed: f64) -> bool {
    vector_row(ui, label, values, speed, [false; N]).contains(&true)
}

/// Like [`vector`], for axes that can be different in the edited objects. Returns which
/// of them the user has changed.
pub fn vector_row<const N: usize>(
    ui: &mut Ui,
    label: &str,
    values: &mut [f32; N],
    speed: f64,
    mixed: [bool; N],
) -> [bool; N] {
    let names = std::array::from_fn(|axis| ["X", "Y", "Z", "W"].get(axis).copied().unwrap_or(""));
    numbers_row(ui, label, names, 14.0, values, speed, mixed)
}

/// Several numbers in one row, each with a short name. Returns which of them the user has
/// changed.
pub fn numbers_row<const N: usize>(
    ui: &mut Ui,
    label: &str,
    names: [&str; N],
    name_width: f32,
    values: &mut [f32; N],
    speed: f64,
    mixed: [bool; N],
) -> [bool; N] {
    let mut changed = [false; N];
    theme::property(ui, label, |ui| {
        const SPACING: f32 = 4.0;
        let count = N as f32;
        let width = (ui.available_width() - SPACING * (count - 1.0)) / count;
        let width = width.max(name_width + 24.0);
        for (axis, value) in values.iter_mut().enumerate() {
            // The name and the number look like one field.
            ui.spacing_mut().item_spacing.x = 0.0;
            let height = ui.spacing().interact_size.y;
            let (rect, _) = ui.allocate_exact_size(vec2(name_width, height), Sense::hover());
            let field = rect.with_max_x(rect.left() + width);
            ui.painter().rect_filled(field, theme::CORNER, theme::INPUT);
            let color = match names[axis] {
                "X" => theme::AXIS_X,
                "Y" => theme::AXIS_Y,
                "Z" => theme::AXIS_Z,
                _ => theme::TEXT_WEAK,
            };
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                names[axis],
                FontId::proportional(11.0),
                color,
            );
            let field = DragValue::new(value).speed(speed);
            changed[axis] = number(ui, field, width - name_width, mixed[axis]);
            if axis + 1 < N {
                ui.add_space(SPACING);
            }
        }
    });
    changed
}

fn number(ui: &mut Ui, field: DragValue<'_>, width: f32, mixed: bool) -> bool {
    if mixed {
        theme::mixed_number_field(ui, field, width)
    } else {
        theme::number_field(ui, field, width).changed()
    }
}

/// Adds one value with its label. `field` can have a range as an attribute.
fn row(
    ui: &mut Ui,
    label: &str,
    value: &mut dyn PartialReflect,
    field: Option<&NamedField>,
    mixed: bool,
    sources: Sources<'_>,
) -> bool {
    if let Some(sprite) = value.try_downcast_mut::<SpriteReference>() {
        return asset_row(ui, label, sprite, |ui, current| {
            asset_fields::sprite_field(ui, sources.assets, current, mixed)
        });
    }
    if let Some(font) = value.try_downcast_mut::<FontReference>() {
        return asset_row(ui, label, font, |ui, current| {
            asset_fields::font_field(ui, sources.assets, current, mixed)
        });
    }
    if let Some(actions) = value.try_downcast_mut::<InputActionsReference>() {
        return asset_row(ui, label, actions, |ui, current| {
            asset_fields::input_actions_field(ui, sources.assets, current, mixed)
        });
    }
    if let Some(mesh) = value.try_downcast_mut::<MeshReference>() {
        return asset_row(ui, label, mesh, |ui, current| {
            asset_fields::mesh_field(ui, sources.assets, current, mixed)
        });
    }
    if let Some(clip) = value.try_downcast_mut::<AudioClipReference>() {
        return asset_row(ui, label, clip, |ui, current| {
            asset_fields::audio_field(ui, sources.assets, current, mixed)
        });
    }
    if let Some(controller) = value.try_downcast_mut::<ControllerReference>() {
        return asset_row(ui, label, controller, |ui, current| {
            asset_fields::controller_field(ui, sources.assets, current, mixed)
        });
    }
    if let Some(avatar) = value.try_downcast_mut::<AvatarReference>() {
        return asset_row(ui, label, avatar, |ui, current| {
            asset_fields::avatar_field(ui, sources.assets, current, mixed)
        });
    }
    if let Some(LayerMask(mask)) = value.try_downcast_mut::<LayerMask>() {
        return layer_mask_row(ui, label, mask, sources.layers, mixed);
    }
    if let Some(image) = value.try_downcast_mut::<ImageReference>() {
        return asset_row(ui, label, image, |ui, current| {
            asset_fields::image_field(ui, sources.assets, current, mixed)
        });
    }
    if let Some(vector3) = value.try_downcast_mut::<Vec3>() {
        return vector(ui, label, vector3.as_mut(), 0.05);
    }
    if let Some(vector2) = value.try_downcast_mut::<Vec2>() {
        return vector(ui, label, vector2.as_mut(), 0.05);
    }
    if let Some(color) = value.try_downcast_mut::<Color>() {
        let has_alpha = field.is_some_and(|f| f.get_attribute::<WithAlpha>().is_some());
        return color_row(ui, label, color, has_alpha, mixed);
    }
    if let Some(text) = value.try_downcast_mut::<String>() {
        if field.is_some_and(|f| f.get_attribute::<SortingLayerName>().is_some()) {
            return name_row(ui, label, text, sources.sorting_layers, mixed);
        }
        if field.is_some_and(|f| f.get_attribute::<MixerGroupName>().is_some()) {
            return name_row(ui, label, text, sources.mixer_groups, mixed);
        }
        if field.is_some_and(|f| f.get_attribute::<Multiline>().is_some()) {
            return multiline_row(ui, label, text, mixed);
        }
        return text_row(ui, label, text, mixed);
    }
    if let Some(checked) = value.try_downcast_mut::<bool>() {
        return bool_row(ui, label, checked, mixed);
    }
    macro_rules! numbers {
        ($speed:literal: $($type:ty)*) => {$(
            if let Some(number) = value.try_downcast_mut::<$type>() {
                let range = field.and_then(|f| f.get_attribute::<RangeInclusive<$type>>());
                return number_row(ui, label, number, range, $speed, mixed);
            }
        )*};
    }
    numbers!(0.02: f32 f64);
    numbers!(0.1: i8 i16 i32 i64 isize u8 u16 u32 u64 usize);

    if let Some(TypeInfo::Enum(_)) = value.get_represented_type_info() {
        return enum_row(ui, label, value, mixed);
    }
    if let ReflectMut::Struct(_) = value.reflect_mut() {
        // Changing one of its fields makes all of it the same everywhere.
        let response = egui::CollapsingHeader::new(label)
            .default_open(true)
            .show(ui, |ui| {
                !fields(ui, value, &Mixed::default(), sources).is_empty()
            });
        return response.body_returned.unwrap_or(false);
    }
    theme::property(ui, label, |ui| {
        ui.weak("Cannot be edited here");
    });
    false
}

fn asset_row<T: Copy>(
    ui: &mut Ui,
    label: &str,
    value: &mut T,
    field: impl FnOnce(&mut Ui, T) -> Option<T>,
) -> bool {
    let mut chosen = None;
    theme::property(ui, label, |ui| chosen = field(ui, *value));
    if let Some(chosen) = chosen {
        *value = chosen;
    }
    chosen.is_some()
}

fn name_row(ui: &mut Ui, label: &str, name: &mut String, names: &[String], mixed: bool) -> bool {
    let is_known = names.contains(name);
    let shown = if is_known || mixed {
        name.clone()
    } else {
        format!("{name} (missing)")
    };
    let mut chosen = None;
    theme::property(ui, label, |ui| {
        ComboBox::from_id_salt(label)
            .selected_text(if mixed { theme::MIXED } else { &shown })
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for layer in names {
                    let is_current = layer == name && !mixed;
                    if ui.selectable_label(is_current, layer).clicked() {
                        chosen = Some(layer.clone());
                    }
                }
                ui.separator();
                ui.weak("Project Settings, Tags and Layers\nhas the list of layers");
            });
    });
    let changed = chosen.is_some();
    if let Some(chosen) = chosen {
        *name = chosen;
    }
    changed
}

fn multiline_row(ui: &mut Ui, label: &str, text: &mut String, mixed: bool) -> bool {
    ui.label(label);
    let mut shown = if mixed { String::new() } else { text.clone() };
    let edit = TextEdit::multiline(&mut shown)
        .hint_text(if mixed { theme::MIXED } else { "" })
        .desired_rows(3)
        .desired_width(f32::INFINITY);
    let changed = ui.add(edit).changed();
    if changed {
        *text = shown;
    }
    changed
}

/// A field that is empty at first if the text is not the same everywhere.
pub fn text_field(ui: &mut Ui, text: &mut String, mixed: bool) -> bool {
    let mut shown = if mixed {
        String::new()
    } else {
        std::mem::take(text)
    };
    let edit = TextEdit::singleline(&mut shown)
        .hint_text(if mixed { theme::MIXED } else { "" })
        .desired_width(f32::INFINITY);
    let changed = ui.add(edit).changed();
    if changed || !mixed {
        *text = shown;
    }
    changed
}

pub fn text_row(ui: &mut Ui, label: &str, text: &mut String, mixed: bool) -> bool {
    let mut changed = false;
    theme::property(ui, label, |ui| changed = text_field(ui, text, mixed));
    changed
}

pub fn bool_row(ui: &mut Ui, label: &str, checked: &mut bool, mixed: bool) -> bool {
    let mut changed = false;
    theme::property(ui, label, |ui| changed = checkbox(ui, checked, "", mixed));
    changed
}

pub fn number_row<N: Numeric>(
    ui: &mut Ui,
    label: &str,
    value: &mut N,
    range: Option<&RangeInclusive<N>>,
    speed: f64,
    mixed: bool,
) -> bool {
    let mut changed = false;
    theme::property(ui, label, |ui| {
        let mut field = DragValue::new(value).speed(speed);
        if let Some(range) = range {
            field = field.range(range.clone());
        }
        changed = number(ui, field, ui.available_width(), mixed);
    });
    changed
}

pub fn color_row(
    ui: &mut Ui,
    label: &str,
    color: &mut Color,
    has_alpha: bool,
    mixed: bool,
) -> bool {
    let mut changed = false;
    theme::property(ui, label, |ui| {
        ui.spacing_mut().interact_size.x = 60.0;
        let mut channels = color.to_bytes();
        let button = if has_alpha {
            ui.color_edit_button_srgba_unmultiplied(&mut channels)
        } else {
            let [r, g, b, _] = &mut channels;
            let mut opaque = [*r, *g, *b];
            let button = ui.color_edit_button_srgb(&mut opaque);
            [*r, *g, *b] = opaque;
            button
        };
        if button.changed() {
            // Three digits are enough to get the same color back.
            let [r, g, b, a] = channels.map(|c| (f32::from(c) / 255.0 * 1000.0).round() / 1000.0);
            *color = Color::new(r, g, b).with_alpha(if has_alpha { a } else { color.a });
            changed = true;
        }
        if mixed {
            ui.label(theme::MIXED)
                .on_hover_text("The objects have different colors");
        }
    });
    changed
}

/// A set of layers, one bit for each.
pub fn layer_mask_row(
    ui: &mut Ui,
    label: &str,
    mask: &mut i32,
    layers: &[String],
    mixed: bool,
) -> bool {
    let named: Vec<_> = (0..32)
        .zip(layers)
        .filter(|(_, name)| !name.is_empty())
        .collect();
    let selected: Vec<_> = named
        .iter()
        .filter(|(layer, _)| *mask & (1 << layer) != 0)
        .collect();
    let text = match selected.as_slice() {
        _ if mixed => theme::MIXED.to_owned(),
        _ if *mask == 0 => "Nothing".to_owned(),
        _ if *mask == -1 => "Everything".to_owned(),
        [(_, name)] => (*name).clone(),
        _ => "Mixed…".to_owned(),
    };
    let mut changed = false;
    theme::property(ui, label, |ui| {
        ComboBox::from_id_salt(label)
            .selected_text(text)
            .width(ui.available_width())
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                for (value, name) in [(0, "Nothing"), (-1, "Everything")] {
                    let is_current = *mask == value && !mixed;
                    if ui.selectable_label(is_current, name).clicked() && !is_current {
                        *mask = value;
                        changed = true;
                    }
                }
                for (layer, name) in &named {
                    let mut is_selected = *mask & (1 << layer) != 0;
                    if theme::checkbox(ui, &mut is_selected, name, false).changed() {
                        *mask ^= 1 << layer;
                        changed = true;
                    }
                }
            });
    });
    changed
}

/// Returns the option that the user chose, if it is another one.
pub fn choice_row<'a>(
    ui: &mut Ui,
    label: &str,
    current: &str,
    options: impl Iterator<Item = &'a str>,
    mixed: bool,
) -> Option<&'a str> {
    let mut chosen = None;
    theme::property(ui, label, |ui| {
        ComboBox::from_id_salt(label)
            .selected_text(if mixed {
                theme::MIXED.to_owned()
            } else {
                readable(current)
            })
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for name in options {
                    let is_current = name == current && !mixed;
                    if ui.selectable_label(is_current, readable(name)).clicked() && !is_current {
                        chosen = Some(name);
                    }
                }
            });
    });
    chosen
}

/// Only variants without fields can be chosen.
fn enum_row(ui: &mut Ui, label: &str, value: &mut dyn PartialReflect, mixed: bool) -> bool {
    let Some(TypeInfo::Enum(info)) = value.get_represented_type_info() else {
        return false;
    };
    let ReflectMut::Enum(current) = value.reflect_mut() else {
        return false;
    };
    let current = current.variant_name().to_owned();
    let options = info.iter().filter_map(|variant| match variant {
        VariantInfo::Unit(variant) => Some(variant.name()),
        _ => None,
    });
    let chosen = choice_row(ui, label, &current, options, mixed);
    match chosen {
        Some(name) => value
            .try_apply(&DynamicEnum::new(name, DynamicVariant::Unit))
            .is_ok(),
        None => false,
    }
}

/// Turns `field_of_view` and `FieldOfView` into `Field Of View`.
pub fn readable(name: &str) -> String {
    let mut result = String::new();
    let mut previous_is_lowercase = false;
    for c in name.chars() {
        if c == '_' {
            result.push(' ');
            previous_is_lowercase = false;
            continue;
        }
        if c.is_uppercase() && previous_is_lowercase {
            result.push(' ');
        }
        if result.is_empty() || result.ends_with(' ') {
            result.extend(c.to_uppercase());
        } else {
            result.push(c);
        }
        previous_is_lowercase = c.is_lowercase() || c.is_ascii_digit();
    }
    result
}

#[cfg(test)]
mod tests {
    use engine_editor::engine_scene::components::{MeshRenderer, Transform};

    use super::*;

    #[test]
    fn names_become_readable() {
        assert_eq!(readable("field_of_view"), "Field Of View");
        assert_eq!(readable("DirectionalLight"), "Directional Light");
        assert_eq!(readable("speed"), "Speed");
    }

    #[test]
    fn only_changed_parts_are_copied() {
        let source = Transform {
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Vec3::ZERO,
            scale: Vec3::splat(4.0),
        };
        let mut target = Transform::from_position(Vec3::new(1.0, 5.0, 6.0));
        let mut mixed = Mixed::default();
        mixed.compare(&source, &target);
        assert_eq!(mixed.axes::<3>("position"), [false, true, true]);
        assert_eq!(mixed.axes::<3>("rotation"), [false; 3]);
        assert_eq!(mixed.axes::<3>("scale"), [true; 3]);

        // As the Inspector does it: the source can be a copy without its type.
        let copy = source.to_dynamic().unwrap();
        let parts = [
            FieldPart::new("position", Some(1)),
            FieldPart::new("scale", None),
        ];
        assert!(copy_parts(&*copy, &mut target, &parts));
        assert_eq!(target.position, Vec3::new(1.0, 2.0, 6.0));
        assert_eq!(target.scale, Vec3::splat(4.0));

        let (red, blue) = (Color::new(1.0, 0.0, 0.0), Color::new(0.0, 0.0, 1.0));
        let renderer = |color| MeshRenderer {
            color,
            ..Default::default()
        };
        let mut mixed = Mixed::default();
        mixed.compare(&renderer(red), &renderer(blue));
        assert!(mixed.contains("color") && !mixed.contains("mesh"));
    }
}
