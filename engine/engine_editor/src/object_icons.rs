//! Which icon stands for an object, a component or a template.

use egui::Color32;
use engine_scene::{
    ObjectId, Scene,
    animation::ANIMATOR,
    audio::{AUDIO_LISTENER, AUDIO_SOURCE},
    engine_assets::BuiltinSprite,
    ik::{CHAIN_IK, FOOT_IK, LOOK_AT_IK, TWO_BONE_IK},
    input::EVENT_SYSTEM,
    mesh::PrimitiveMesh,
    templates::{ObjectTemplate, UiTemplate},
};

use crate::theme::{
    icons::{self, Icon},
    kind,
};

/// Components of the engine. The first one that an object has decides about its icon, so
/// those that say most about it are at the top.
const COMPONENTS: &[(&str, Icon, Color32)] = &[
    ("engine.camera", icons::CAMERA, kind::VIEW),
    ("engine.directional_light", icons::LIGHT, kind::VIEW),
    ("engine.point_light", icons::BULB, kind::VIEW),
    ("engine.spot_light", icons::SPOT, kind::VIEW),
    ("engine.sky", icons::SKY, kind::VIEW),
    (EVENT_SYSTEM, icons::EVENT, kind::INPUT),
    ("engine.canvas", icons::CANVAS, kind::UI),
    ("engine.button", icons::BUTTON, kind::UI),
    ("engine.slider", icons::SLIDER, kind::UI),
    ("engine.toggle", icons::TOGGLE, kind::UI),
    ("engine.input_field", icons::INPUT_FIELD, kind::UI),
    ("engine.dropdown", icons::DROPDOWN, kind::UI),
    ("engine.scrollbar", icons::SCROLLBAR, kind::UI),
    ("engine.scroll_rect", icons::SCROLL, kind::UI),
    ("engine.text", icons::TEXT, kind::UI),
    ("engine.image", icons::IMAGE, kind::UI),
    ("engine.horizontal_layout_group", icons::LAYOUT, kind::UI),
    ("engine.vertical_layout_group", icons::LAYOUT, kind::UI),
    ("engine.grid_layout_group", icons::LAYOUT, kind::UI),
    ("engine.mesh_renderer", icons::MESH, kind::THREE_D),
    ("engine.skinned_mesh_renderer", icons::BONES, kind::THREE_D),
    ("engine.sprite_renderer", icons::IMAGE, kind::TWO_D),
    ("engine.rect_mask_2d", icons::MASK, kind::UI),
    ("engine.mask", icons::MASK, kind::UI),
    ("engine.safe_area", icons::CANVAS, kind::UI),
    ("engine.aspect_ratio_fitter", icons::SCALE, kind::UI),
    ("engine.shadow", icons::SHADOW, kind::UI),
    ("engine.outline", icons::OUTLINE, kind::UI),
    ("engine.layout_element", icons::LAYOUT, kind::UI),
    ("engine.content_size_fitter", icons::LAYOUT, kind::UI),
    ("engine.canvas_scaler", icons::SCALE, kind::UI),
    ("engine.rect_transform", icons::RECT, kind::UI),
    ("engine.player_input", icons::INPUT, kind::INPUT),
    (ANIMATOR, icons::ANIMATOR, kind::ANIMATION),
    (TWO_BONE_IK, icons::IK, kind::ANIMATION),
    (LOOK_AT_IK, icons::LOOK, kind::ANIMATION),
    (CHAIN_IK, icons::JOINT, kind::ANIMATION),
    (FOOT_IK, icons::IK, kind::ANIMATION),
    (AUDIO_SOURCE, icons::SOUND, kind::SOUND),
    (AUDIO_LISTENER, icons::SOUND, kind::NEUTRAL),
    ("engine.rigidbody", icons::BODY, kind::PHYSICS),
    ("engine.rigidbody_2d", icons::BODY, kind::PHYSICS),
    ("engine.box_collider", icons::COLLIDER, kind::PHYSICS),
    ("engine.box_collider_2d", icons::COLLIDER, kind::PHYSICS),
    ("engine.mesh_collider", icons::COLLIDER, kind::PHYSICS),
    (
        "engine.sphere_collider",
        icons::COLLIDER_ROUND,
        kind::PHYSICS,
    ),
    (
        "engine.circle_collider_2d",
        icons::COLLIDER_ROUND,
        kind::PHYSICS,
    ),
    (
        "engine.capsule_collider",
        icons::COLLIDER_CAPSULE,
        kind::PHYSICS,
    ),
    (
        "engine.capsule_collider_2d",
        icons::COLLIDER_CAPSULE,
        kind::PHYSICS,
    ),
    ("engine.fixed_joint", icons::JOINT, kind::PHYSICS),
    ("engine.hinge_joint", icons::JOINT, kind::PHYSICS),
    ("engine.spring_joint", icons::JOINT, kind::PHYSICS),
];

/// The icon of a component and its colour. Those of extensions share one.
pub fn component_icon(component: &str) -> (Icon, Color32) {
    if component == "engine.transform" {
        return (icons::TRANSFORM, kind::NEUTRAL);
    }
    COMPONENTS
        .iter()
        .find(|(id, ..)| *id == component)
        .map_or((icons::COMPONENT, kind::NEUTRAL), |(_, icon, color)| {
            (*icon, *color)
        })
}

/// The icon of an object: that of its most important component.
pub fn object_icon(scene: &Scene, id: ObjectId) -> (Icon, Color32) {
    let found = COMPONENTS
        .iter()
        .find(|(component, ..)| scene.has_component(id, component));
    match found {
        Some((_, icon, color)) => (*icon, *color),
        None if !scene.scripts(id).is_empty() => (icons::SCRIPT, kind::SCRIPT),
        None => (icons::OBJECT, kind::NEUTRAL),
    }
}

pub(crate) fn template_icon(template: ObjectTemplate) -> (Icon, Color32) {
    match template {
        ObjectTemplate::Empty => (icons::OBJECT, kind::NEUTRAL),
        ObjectTemplate::Camera => (icons::CAMERA, kind::VIEW),
        ObjectTemplate::DirectionalLight => (icons::LIGHT, kind::VIEW),
        ObjectTemplate::PointLight => (icons::BULB, kind::VIEW),
        ObjectTemplate::SpotLight => (icons::SPOT, kind::VIEW),
        ObjectTemplate::AudioSource => (icons::SOUND, kind::SOUND),
        ObjectTemplate::Sky => (icons::SKY, kind::VIEW),
        ObjectTemplate::Mesh(mesh) => {
            let icon = match mesh {
                PrimitiveMesh::Cube => icons::MESH,
                PrimitiveMesh::Sphere => icons::SPHERE,
                PrimitiveMesh::Capsule => icons::CAPSULE,
                PrimitiveMesh::Cylinder => icons::CYLINDER,
                PrimitiveMesh::Plane => icons::PLANE,
                PrimitiveMesh::Quad => icons::SQUARE,
            };
            (icon, kind::THREE_D)
        }
        ObjectTemplate::Sprite(sprite) => {
            let icon = match sprite {
                BuiltinSprite::Square => icons::SQUARE,
                BuiltinSprite::Circle => icons::CIRCLE,
                BuiltinSprite::Capsule => icons::CAPSULE,
                BuiltinSprite::Triangle => icons::TRIANGLE,
                BuiltinSprite::Hexagon => icons::HEXAGON,
                _ => icons::IMAGE,
            };
            (icon, kind::TWO_D)
        }
        ObjectTemplate::StaticSprite => (icons::COLLIDER, kind::PHYSICS),
        ObjectTemplate::DynamicSprite => (icons::BODY, kind::PHYSICS),
        ObjectTemplate::Ui(element) => {
            let icon = match element {
                UiTemplate::Canvas => icons::CANVAS,
                UiTemplate::Panel => icons::SQUARE,
                UiTemplate::Image => icons::IMAGE,
                UiTemplate::Text => icons::TEXT,
                UiTemplate::Button => icons::BUTTON,
                UiTemplate::Slider => icons::SLIDER,
                UiTemplate::Toggle => icons::TOGGLE,
                UiTemplate::Scrollbar => icons::SCROLLBAR,
                UiTemplate::ScrollView => icons::SCROLL,
                UiTemplate::InputField => icons::INPUT_FIELD,
                UiTemplate::Dropdown => icons::DROPDOWN,
                UiTemplate::EventSystem => return component_icon(EVENT_SYSTEM),
            };
            (icon, kind::UI)
        }
    }
}

#[cfg(test)]
mod tests {
    use engine_scene::ComponentRegistry;

    use super::*;

    #[test]
    fn components_with_icons_exist() {
        let registry = ComponentRegistry::with_engine_components();
        for (id, ..) in COMPONENTS {
            assert!(registry.get(id).is_some(), "{id}");
        }
        // And the other way round, so that new components are not forgotten.
        for info in registry.iter() {
            let is_listed = COMPONENTS.iter().any(|(id, ..)| *id == info.id());
            assert!(
                is_listed || info.id() == "engine.transform",
                "{}",
                info.id()
            );
        }
    }
}
