//! The objects offered in the GameObject menu.

use bevy_ecs::bundle::Bundle;
use engine_assets::BuiltinSprite;
use glam::{Vec2, vec2, vec3};

use crate::{
    ObjectId, ObjectReference, Scene,
    audio::AudioSource,
    components::{
        Camera, Color, DirectionalLight, MeshRenderer, PointLight, Sky, SpotLight, Transform,
    },
    input::{EVENT_SYSTEM, EventSystem},
    mesh::PrimitiveMesh,
    physics::{BoxCollider, CapsuleCollider, MeshCollider, SphereCollider},
    physics_2d::{COLLIDERS_2D, RIGIDBODY_2D},
    sprites::SpriteRenderer,
    ui::{
        Button, Canvas, CanvasScaler, Image, ImageType, RectTransform, Slider, Text, TextAnchor,
        Toggle, canvas_of,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectTemplate {
    Empty,
    Mesh(PrimitiveMesh),
    Camera,
    DirectionalLight,
    PointLight,
    SpotLight,
    Sky,
    AudioSource,
    Sprite(BuiltinSprite),
    /// A square that others collide with.
    StaticSprite,
    /// A square that 2D physics moves.
    DynamicSprite,
    Ui(UiTemplate),
}

/// Elements of a user interface. They are created in a canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiTemplate {
    Canvas,
    Panel,
    Image,
    Text,
    Button,
    Slider,
    Toggle,
    EventSystem,
}

impl UiTemplate {
    pub const ALL: [Self; 8] = [
        Self::Text,
        Self::Image,
        Self::Panel,
        Self::Button,
        Self::Slider,
        Self::Toggle,
        Self::Canvas,
        Self::EventSystem,
    ];
}

impl ObjectTemplate {
    pub fn name(self) -> &'static str {
        match self {
            Self::Empty => "GameObject",
            Self::Mesh(PrimitiveMesh::Cube) => "Cube",
            Self::Mesh(PrimitiveMesh::Sphere) => "Sphere",
            Self::Mesh(PrimitiveMesh::Capsule) => "Capsule",
            Self::Mesh(PrimitiveMesh::Cylinder) => "Cylinder",
            Self::Mesh(PrimitiveMesh::Plane) => "Plane",
            Self::Mesh(PrimitiveMesh::Quad) => "Quad",
            Self::Camera => "Camera",
            Self::DirectionalLight => "Directional Light",
            Self::PointLight => "Point Light",
            Self::AudioSource => "Audio Source",
            Self::SpotLight => "Spot Light",
            Self::Sky => "Sky",
            Self::Sprite(sprite) => sprite.name(),
            Self::StaticSprite => "Static Sprite",
            Self::DynamicSprite => "Dynamic Sprite",
            Self::Ui(UiTemplate::Canvas) => "Canvas",
            Self::Ui(UiTemplate::Panel) => "Panel",
            Self::Ui(UiTemplate::Image) => "Image",
            Self::Ui(UiTemplate::Text) => "Text",
            Self::Ui(UiTemplate::Button) => "Button",
            Self::Ui(UiTemplate::Slider) => "Slider",
            Self::Ui(UiTemplate::Toggle) => "Toggle",
            Self::Ui(UiTemplate::EventSystem) => "EventSystem",
        }
    }

    /// Creates the object as the last child of `parent`. Elements of a user interface
    /// are created in a canvas instead if `parent` does not belong to one.
    pub fn create(self, scene: &mut Scene, parent: Option<ObjectId>) -> ObjectId {
        if let Self::Ui(template) = self {
            return create_ui(template, self.name(), scene, parent);
        }
        if matches!(self, Self::StaticSprite | Self::DynamicSprite) {
            let id = Self::Sprite(BuiltinSprite::Square).create(scene, parent);
            scene.set_name(id, self.name());
            scene.add_component(id, COLLIDERS_2D[0]);
            if self == Self::DynamicSprite {
                scene.add_component(id, RIGIDBODY_2D);
            }
            return id;
        }
        let id = scene.create(self.name(), parent);
        if let Some(entity) = scene.entity(id)
            && let Ok(mut entity) = scene.world_mut().get_entity_mut(entity)
        {
            match self {
                Self::Empty | Self::StaticSprite | Self::DynamicSprite | Self::Ui(_) => {}
                Self::Sprite(sprite) => {
                    entity.insert(SpriteRenderer {
                        sprite: sprite.into(),
                        ..Default::default()
                    });
                }
                Self::Mesh(mesh) => {
                    entity.insert(MeshRenderer {
                        mesh: mesh.into(),
                        ..Default::default()
                    });
                    match mesh {
                        PrimitiveMesh::Cube => entity.insert(BoxCollider::default()),
                        PrimitiveMesh::Sphere => entity.insert(SphereCollider::default()),
                        PrimitiveMesh::Capsule => entity.insert(CapsuleCollider::default()),
                        PrimitiveMesh::Cylinder | PrimitiveMesh::Plane | PrimitiveMesh::Quad => {
                            entity.insert(MeshCollider {
                                mesh: mesh.into(),
                                ..Default::default()
                            })
                        }
                    };
                }
                Self::Camera => {
                    entity.insert(Camera::default());
                }
                Self::PointLight => {
                    entity.insert((
                        PointLight::default(),
                        Transform::from_position(vec3(0.0, 2.0, 0.0)),
                    ));
                }
                Self::SpotLight => {
                    entity.insert((
                        SpotLight::default(),
                        Transform {
                            rotation: vec3(90.0, 0.0, 0.0),
                            ..Transform::from_position(vec3(0.0, 4.0, 0.0))
                        },
                    ));
                }
                Self::AudioSource => {
                    entity.insert(AudioSource::default());
                }
                Self::Sky => {
                    entity.insert(Sky::default());
                }
                Self::DirectionalLight => {
                    entity.insert((
                        DirectionalLight::default(),
                        Transform {
                            rotation: vec3(50.0, -30.0, 0.0),
                            ..Transform::from_position(vec3(0.0, 3.0, 0.0))
                        },
                    ));
                }
            }
        }
        id
    }
}

fn create_ui(
    template: UiTemplate,
    name: &str,
    scene: &mut Scene,
    parent: Option<ObjectId>,
) -> ObjectId {
    let has_events = |scene: &Scene| {
        let mut objects = scene.descendants(None).into_iter();
        objects.any(|id| scene.component::<EventSystem>(id).is_some())
    };
    if template == UiTemplate::EventSystem {
        let id = scene.create(name, parent);
        scene.add_component(id, EVENT_SYSTEM);
        return id;
    }
    if template == UiTemplate::Canvas {
        let components = (Canvas::default(), CanvasScaler::default());
        let canvas = add(scene, parent, name, RectTransform::default(), components);
        if !has_events(scene) {
            ObjectTemplate::Ui(UiTemplate::EventSystem).create(scene, None);
        }
        return canvas;
    }
    let parent = parent
        .filter(|parent| canvas_of(scene, *parent).is_some())
        .or_else(|| {
            let mut objects = scene.descendants(None).into_iter();
            objects.find(|id| scene.component::<Canvas>(*id).is_some())
        })
        .unwrap_or_else(|| create_ui(UiTemplate::Canvas, "Canvas", scene, None));
    let parent = Some(parent);
    let image = |sprite: BuiltinSprite, color| Image {
        sprite: sprite.into(),
        color,
        image_type: if sprite == BuiltinSprite::Panel {
            ImageType::Sliced
        } else {
            ImageType::Simple
        },
        ..Default::default()
    };
    let label = |text: &str, alignment| Text {
        text: text.to_owned(),
        font_size: 14.0,
        alignment,
        ..Default::default()
    };
    match template {
        UiTemplate::Canvas | UiTemplate::EventSystem | UiTemplate::Image => {
            let rect = RectTransform::default();
            add(scene, parent, name, rect, Image::default())
        }
        UiTemplate::Panel => {
            let image = image(BuiltinSprite::Panel, Color::WHITE.with_alpha(0.4));
            add(scene, parent, name, RectTransform::stretched(0.0), image)
        }
        UiTemplate::Text => {
            let rect = RectTransform::with_size(200.0, 50.0);
            add(scene, parent, name, rect, Text::default())
        }
        UiTemplate::Button => {
            let components = (Button::default(), image(BuiltinSprite::Panel, Color::WHITE));
            let rect = RectTransform::with_size(160.0, 30.0);
            let button = add(scene, parent, name, rect, components);
            let text = label("Button", TextAnchor::MiddleCenter);
            add(
                scene,
                Some(button),
                "Text",
                RectTransform::stretched(0.0),
                text,
            );
            button
        }
        UiTemplate::Slider => {
            let rect = RectTransform::with_size(160.0, 20.0);
            let slider = add(scene, parent, name, rect, Slider::default());
            let bar = RectTransform {
                anchor_min: vec2(0.0, 0.25),
                anchor_max: vec2(1.0, 0.75),
                size_delta: Vec2::ZERO,
                ..Default::default()
            };
            let gray = image(BuiltinSprite::Panel, Color::new(0.75, 0.75, 0.75));
            add(scene, Some(slider), "Background", bar, gray);
            let area = add(scene, Some(slider), "Fill Area", bar, ());
            let blue = image(BuiltinSprite::Panel, Color::new(0.26, 0.55, 0.9));
            let fill = RectTransform::stretched(0.0);
            let fill = add(scene, Some(area), "Fill", fill, blue);
            // Half of the handle can be outside of its area, so that it reaches both ends.
            let area = RectTransform {
                size_delta: vec2(-20.0, 0.0),
                ..RectTransform::stretched(0.0)
            };
            let area = add(scene, Some(slider), "Handle Slide Area", area, ());
            let rect = RectTransform {
                anchor_min: Vec2::ZERO,
                anchor_max: vec2(0.0, 1.0),
                size_delta: vec2(20.0, 0.0),
                ..Default::default()
            };
            let knob = image(BuiltinSprite::Knob, Color::WHITE);
            let handle = add(scene, Some(area), "Handle", rect, knob);
            scene.edit_component(slider, |slider: &mut Slider| {
                slider.fill_rect = ObjectReference::new(Some(fill));
                slider.handle_rect = ObjectReference::new(Some(handle));
                slider.target_graphic = ObjectReference::new(Some(handle));
            });
            slider
        }
        UiTemplate::Toggle => {
            let rect = RectTransform::with_size(160.0, 20.0);
            let toggle = add(scene, parent, name, rect, Toggle::default());
            let left = RectTransform {
                anchor_min: vec2(0.0, 0.5),
                anchor_max: vec2(0.0, 0.5),
                anchored_position: vec2(10.0, 0.0),
                size_delta: vec2(20.0, 20.0),
                ..Default::default()
            };
            let white = image(BuiltinSprite::Panel, Color::WHITE);
            let background = add(scene, Some(toggle), "Background", left, white);
            let dark = image(BuiltinSprite::Checkmark, Color::new(0.2, 0.2, 0.2));
            let checkmark = add(
                scene,
                Some(background),
                "Checkmark",
                RectTransform::stretched(2.0),
                dark,
            );
            let rect = RectTransform {
                anchored_position: vec2(14.0, 0.0),
                size_delta: vec2(-28.0, 0.0),
                ..RectTransform::stretched(0.0)
            };
            let text = label("Toggle", TextAnchor::MiddleLeft);
            add(scene, Some(toggle), "Label", rect, text);
            scene.edit_component(toggle, |toggle: &mut Toggle| {
                toggle.checkmark = ObjectReference::new(Some(checkmark));
                toggle.target_graphic = ObjectReference::new(Some(background));
            });
            toggle
        }
    }
}

fn add(
    scene: &mut Scene,
    parent: Option<ObjectId>,
    name: &str,
    rect: RectTransform,
    components: impl Bundle,
) -> ObjectId {
    let id = scene.create(name, parent);
    if let Some(entity) = scene.entity(id)
        && let Ok(mut entity) = scene.world_mut().get_entity_mut(entity)
    {
        entity.insert((rect, components));
    }
    id
}

/// Fills an empty scene with a camera and a light.
pub fn default_scene(scene: &mut Scene) {
    let camera = ObjectTemplate::Camera.create(scene, None);
    scene.set_name(camera, "Main Camera");
    scene.edit_component(camera, |transform: &mut Transform| {
        transform.position = vec3(0.0, 1.0, -10.0);
    });
    ObjectTemplate::DirectionalLight.create(scene, None);
    ObjectTemplate::Sky.create(scene, None);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::{
        ComponentRegistry,
        render::game_view,
        ui::{EventArgument, EventCall},
    };

    #[test]
    fn user_interfaces_share_a_canvas() {
        let mut scene = Scene::new(Arc::new(ComponentRegistry::with_engine_components()));
        ObjectTemplate::Camera.create(&mut scene, None);
        let other = ObjectTemplate::Empty.create(&mut scene, None);
        let create = |scene: &mut Scene, template, parent| {
            ObjectTemplate::Ui(template).create(scene, parent)
        };
        let button = create(&mut scene, UiTemplate::Button, Some(other));
        let canvas = scene.parent(button).unwrap();
        assert!(scene.component::<Canvas>(canvas).is_some());
        assert_eq!(scene.parent(canvas), None);
        let toggle = create(&mut scene, UiTemplate::Toggle, None);
        assert_eq!(scene.parent(toggle), Some(canvas));
        let slider = create(&mut scene, UiTemplate::Slider, Some(button));
        assert_eq!(scene.parent(slider), Some(button));

        // Everything is visible, and copies use their own parts.
        let copy = scene.duplicate(slider).unwrap();
        let fill = |id| scene.component::<Slider>(id).unwrap().fill_rect.get();
        assert!(scene.is_within(fill(copy).unwrap(), copy));
        assert_ne!(fill(copy), fill(slider));
        // So do the methods of a button.
        let call = EventCall {
            target: ObjectReference::new(Some(button)),
            class: "Menu".to_owned(),
            method: "Play".to_owned(),
            argument: EventArgument::Number(0.5),
        };
        scene.edit_component(button, |button: &mut Button| {
            button.on_click.0 = vec![call.clone()];
        });
        scene.restore(&scene.snapshot());
        assert_eq!(
            scene.component::<Button>(button).unwrap().on_click.0,
            [call]
        );
        let second = scene.duplicate(button).unwrap();
        let calls = &scene.component::<Button>(second).unwrap().on_click.0;
        assert_eq!(calls[0].target.get(), Some(second));
        scene.remove(second);

        let sprites = game_view(&scene, vec2(800.0, 600.0))
            .unwrap()
            .contents
            .sprites;
        // The empty bars of the sliders have no area, but count as well.
        assert_eq!(sprites.objects, 2 + 3 + 2 * 3);
    }
}
