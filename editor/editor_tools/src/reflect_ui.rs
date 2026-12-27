//! Controls for values whose type is only known at run time.

use std::ops::RangeInclusive;

use egui::{Align2, ComboBox, DragValue, FontId, Sense, TextEdit, Ui, emath::Numeric, vec2};
use engine_editor::{
    engine_scene::{
        bevy_reflect::{
            NamedField, PartialReflect, ReflectMut, TypeInfo,
            enums::{DynamicEnum, DynamicVariant, VariantInfo},
        },
        components::Color,
        glam::{Vec2, Vec3},
    },
    theme,
};

/// Adds a row for every field of a struct. Returns whether a value was changed.
pub fn fields(ui: &mut Ui, value: &mut dyn PartialReflect) -> bool {
    let info = match value.get_represented_type_info() {
        Some(TypeInfo::Struct(info)) => info,
        _ => return row(ui, "Value", value, None),
    };
    let ReflectMut::Struct(value) = value.reflect_mut() else {
        return false;
    };
    let mut changed = false;
    for index in 0..value.field_len() {
        let field = info.field_at(index);
        let label = readable(value.name_at(index).unwrap_or_default());
        if let Some(value) = value.field_at_mut(index) {
            changed |= ui.push_id(index, |ui| row(ui, &label, value, field)).inner;
        }
    }
    if value.field_len() == 0 {
        ui.weak("No settings");
    }
    changed
}

/// Three numbers for the axes of a vector.
pub fn vector<const N: usize>(ui: &mut Ui, label: &str, values: &mut [f32; N], speed: f64) -> bool {
    let mut changed = false;
    theme::property(ui, label, |ui| {
        const LETTER: f32 = 10.0;
        const SPACING: f32 = 2.0;
        let count = N as f32;
        let width = (ui.available_width() + SPACING) / count - LETTER - SPACING * 2.0;
        ui.spacing_mut().item_spacing.x = SPACING;
        for (name, value) in ["X", "Y", "Z", "W"].into_iter().zip(values) {
            let size = vec2(LETTER, ui.spacing().interact_size.y);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                name,
                FontId::proportional(12.0),
                theme::TEXT,
            );
            let field = DragValue::new(value).speed(speed);
            changed |= theme::number_field(ui, field, width.max(24.0)).changed();
        }
    });
    changed
}

/// Adds one value with its label. `field` can have a range as an attribute.
fn row(
    ui: &mut Ui,
    label: &str,
    value: &mut dyn PartialReflect,
    field: Option<&NamedField>,
) -> bool {
    if let Some(vector3) = value.try_downcast_mut::<Vec3>() {
        return vector(ui, label, vector3.as_mut(), 0.05);
    }
    if let Some(vector2) = value.try_downcast_mut::<Vec2>() {
        return vector(ui, label, vector2.as_mut(), 0.05);
    }
    if let Some(color) = value.try_downcast_mut::<Color>() {
        return color_row(ui, label, color);
    }
    if let Some(text) = value.try_downcast_mut::<String>() {
        return text_row(ui, label, text);
    }
    if let Some(checked) = value.try_downcast_mut::<bool>() {
        return bool_row(ui, label, checked);
    }
    macro_rules! numbers {
        ($speed:literal: $($type:ty)*) => {$(
            if let Some(number) = value.try_downcast_mut::<$type>() {
                let range = field.and_then(|f| f.get_attribute::<RangeInclusive<$type>>());
                return number_row(ui, label, number, range, $speed);
            }
        )*};
    }
    numbers!(0.02: f32 f64);
    numbers!(0.1: i8 i16 i32 i64 isize u8 u16 u32 u64 usize);

    if let Some(TypeInfo::Enum(_)) = value.get_represented_type_info() {
        return enum_row(ui, label, value);
    }
    if let ReflectMut::Struct(_) = value.reflect_mut() {
        let response = egui::CollapsingHeader::new(label)
            .default_open(true)
            .show(ui, |ui| fields(ui, value));
        return response.body_returned.unwrap_or(false);
    }
    theme::property(ui, label, |ui| {
        ui.weak("Cannot be edited here");
    });
    false
}

pub fn text_row(ui: &mut Ui, label: &str, text: &mut String) -> bool {
    let mut changed = false;
    theme::property(ui, label, |ui| {
        let edit = TextEdit::singleline(text).desired_width(f32::INFINITY);
        changed = ui.add(edit).changed();
    });
    changed
}

pub fn bool_row(ui: &mut Ui, label: &str, checked: &mut bool) -> bool {
    let mut changed = false;
    theme::property(ui, label, |ui| changed = ui.checkbox(checked, "").changed());
    changed
}

pub fn number_row<N: Numeric>(
    ui: &mut Ui,
    label: &str,
    value: &mut N,
    range: Option<&RangeInclusive<N>>,
    speed: f64,
) -> bool {
    let mut changed = false;
    theme::property(ui, label, |ui| {
        let mut field = DragValue::new(value).speed(speed);
        if let Some(range) = range {
            field = field.range(range.clone());
        }
        changed = theme::number_field(ui, field, ui.available_width()).changed();
    });
    changed
}

pub fn color_row(ui: &mut Ui, label: &str, color: &mut Color) -> bool {
    let mut changed = false;
    theme::property(ui, label, |ui| {
        ui.spacing_mut().interact_size.x = 60.0;
        let mut channels = [color.r, color.g, color.b].map(|c| (c * 255.0).round() as u8);
        if ui.color_edit_button_srgb(&mut channels).changed() {
            // Three digits are enough to get the same color back.
            let [r, g, b] = channels.map(|c| (f32::from(c) / 255.0 * 1000.0).round() / 1000.0);
            *color = Color::new(r, g, b);
            changed = true;
        }
    });
    changed
}

/// Returns the option that the user chose, if it is another one.
pub fn choice_row<'a>(
    ui: &mut Ui,
    label: &str,
    current: &str,
    options: impl Iterator<Item = &'a str>,
) -> Option<&'a str> {
    let mut chosen = None;
    theme::property(ui, label, |ui| {
        ComboBox::from_id_salt(label)
            .selected_text(readable(current))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for name in options {
                    let is_current = name == current;
                    if ui.selectable_label(is_current, readable(name)).clicked() && !is_current {
                        chosen = Some(name);
                    }
                }
            });
    });
    chosen
}

/// Only variants without fields can be chosen.
fn enum_row(ui: &mut Ui, label: &str, value: &mut dyn PartialReflect) -> bool {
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
    let chosen = choice_row(ui, label, &current, options);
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
    use super::*;

    #[test]
    fn names_become_readable() {
        assert_eq!(readable("field_of_view"), "Field Of View");
        assert_eq!(readable("DirectionalLight"), "Directional Light");
        assert_eq!(readable("speed"), "Speed");
    }
}
