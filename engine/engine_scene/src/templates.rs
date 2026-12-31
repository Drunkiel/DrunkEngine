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
        Button, Canvas, CanvasScaler, ContentSizeFitter, Dropdown, FillDirection, FontStyle, Image,
        ImageType, InputField, MovementType, NavigationMode, RectMask2D, RectTransform, ScrollRect,
        Scrollbar, Slider, Text, TextAnchor, Toggle, VerticalLayoutGroup, canvas_of,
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
    Scrollbar,
    ScrollView,
    InputField,
    Dropdown,
    EventSystem,
}

impl UiTemplate {
    pub const ALL: [Self; 12] = [
        Self::Text,
        Self::Image,
        Self::Panel,
        Self::Button,
        Self::Slider,
        Self::Toggle,
        Self::Scrollbar,
        Self::ScrollView,
        Self::InputField,
        Self::Dropdown,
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
            Self::Ui(UiTemplate::Scrollbar) => "Scrollbar",
            Self::Ui(UiTemplate::ScrollView) => "Scroll View",
            Self::Ui(UiTemplate::InputField) => "Input Field",
            Self::Ui(UiTemplate::Dropdown) => "Dropdown",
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
        let canvas = add_element(scene, parent, name, RectTransform::default(), components);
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
    match template {
        UiTemplate::Canvas | UiTemplate::EventSystem | UiTemplate::Image => {
            let rect = RectTransform::default();
            add_element(scene, parent, name, rect, Image::default())
        }
        UiTemplate::Scrollbar => {
            let rect = RectTransform::with_size(160.0, 14.0);
            scrollbar(scene, parent, name, rect, FillDirection::LeftToRight)
        }
        UiTemplate::ScrollView => scroll_view(scene, parent, name),
        UiTemplate::InputField => input_field(scene, parent, name),
        UiTemplate::Dropdown => dropdown(scene, parent, name),
        UiTemplate::Panel => {
            let image = image(BuiltinSprite::Panel, Color::WHITE.with_alpha(0.4));
            add_element(scene, parent, name, RectTransform::stretched(0.0), image)
        }
        UiTemplate::Text => {
            let rect = RectTransform::with_size(200.0, 50.0);
            add_element(scene, parent, name, rect, Text::default())
        }
        UiTemplate::Button => {
            let components = (Button::default(), image(BuiltinSprite::Panel, Color::WHITE));
            let rect = RectTransform::with_size(160.0, 30.0);
            let button = add_element(scene, parent, name, rect, components);
            let text = label("Button", TextAnchor::MiddleCenter);
            add_element(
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
            let slider = add_element(scene, parent, name, rect, Slider::default());
            let bar = RectTransform {
                anchor_min: vec2(0.0, 0.25),
                anchor_max: vec2(1.0, 0.75),
                size_delta: Vec2::ZERO,
                ..Default::default()
            };
            let gray = image(BuiltinSprite::Panel, Color::new(0.75, 0.75, 0.75));
            add_element(scene, Some(slider), "Background", bar, gray);
            let area = add_element(scene, Some(slider), "Fill Area", bar, ());
            let blue = image(BuiltinSprite::Panel, Color::new(0.26, 0.55, 0.9));
            let fill = RectTransform::stretched(0.0);
            let fill = add_element(scene, Some(area), "Fill", fill, blue);
            // Half of the handle can be outside of its area, so that it reaches both ends.
            let area = RectTransform {
                size_delta: vec2(-20.0, 0.0),
                ..RectTransform::stretched(0.0)
            };
            let area = add_element(scene, Some(slider), "Handle Slide Area", area, ());
            let rect = RectTransform {
                anchor_min: Vec2::ZERO,
                anchor_max: vec2(0.0, 1.0),
                size_delta: vec2(20.0, 0.0),
                ..Default::default()
            };
            let knob = image(BuiltinSprite::Knob, Color::WHITE);
            let handle = add_element(scene, Some(area), "Handle", rect, knob);
            scene.edit_component(slider, |slider: &mut Slider| {
                slider.fill_rect = ObjectReference::new(Some(fill));
                slider.handle_rect = ObjectReference::new(Some(handle));
                slider.target_graphic = ObjectReference::new(Some(handle));
            });
            slider
        }
        UiTemplate::Toggle => {
            let rect = RectTransform::with_size(160.0, 20.0);
            let toggle = add_element(scene, parent, name, rect, Toggle::default());
            let left = RectTransform {
                anchor_min: vec2(0.0, 0.5),
                anchor_max: vec2(0.0, 0.5),
                anchored_position: vec2(10.0, 0.0),
                size_delta: vec2(20.0, 20.0),
                ..Default::default()
            };
            let white = image(BuiltinSprite::Panel, Color::WHITE);
            let background = add_element(scene, Some(toggle), "Background", left, white);
            let dark = image(BuiltinSprite::Checkmark, Color::new(0.2, 0.2, 0.2));
            let checkmark = add_element(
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
            add_element(scene, Some(toggle), "Label", rect, text);
            scene.edit_component(toggle, |toggle: &mut Toggle| {
                toggle.checkmark = ObjectReference::new(Some(checkmark));
                toggle.target_graphic = ObjectReference::new(Some(background));
            });
            toggle
        }
    }
}

fn image(sprite: BuiltinSprite, color: Color) -> Image {
    Image {
        sprite: sprite.into(),
        color,
        image_type: if sprite == BuiltinSprite::Panel {
            ImageType::Sliced
        } else {
            ImageType::Simple
        },
        ..Default::default()
    }
}

fn label(text: &str, alignment: TextAnchor) -> Text {
    Text {
        text: text.to_owned(),
        font_size: 14.0,
        alignment,
        ..Default::default()
    }
}

/// As large as the parent without these margins.
fn inside(left: f32, right: f32, bottom: f32, top: f32) -> RectTransform {
    RectTransform {
        anchored_position: vec2(left - right, bottom - top) / 2.0,
        size_delta: -vec2(left + right, bottom + top),
        ..RectTransform::stretched(0.0)
    }
}

fn scrollbar(
    scene: &mut Scene,
    parent: Option<ObjectId>,
    name: &str,
    rect: RectTransform,
    direction: FillDirection,
) -> ObjectId {
    let gray = image(
        BuiltinSprite::Panel,
        Color::new(0.8, 0.8, 0.8).with_alpha(0.7),
    );
    let bar = Scrollbar {
        direction,
        ..Default::default()
    };
    let bar = add_element(scene, parent, name, rect, (bar, gray));
    let area = RectTransform::stretched(2.0);
    let area = add_element(scene, Some(bar), "Sliding Area", area, ());
    let dark = image(BuiltinSprite::Panel, Color::new(0.45, 0.45, 0.45));
    let rect = RectTransform::stretched(0.0);
    let handle = add_element(scene, Some(area), "Handle", rect, dark);
    scene.edit_component(bar, |bar: &mut Scrollbar| {
        bar.handle_rect = ObjectReference::new(Some(handle));
        bar.target_graphic = ObjectReference::new(Some(handle));
    });
    bar
}

/// At the right edge of its parent.
fn vertical_scrollbar(scene: &mut Scene, parent: ObjectId, bottom: f32) -> ObjectId {
    let rect = RectTransform {
        anchor_min: vec2(1.0, 0.0),
        anchor_max: Vec2::ONE,
        pivot: Vec2::ONE,
        anchored_position: Vec2::ZERO,
        size_delta: vec2(SCROLLBAR_WIDTH, -bottom),
    };
    let direction = FillDirection::BottomToTop;
    let bar = scrollbar(scene, Some(parent), "Scrollbar Vertical", rect, direction);
    skip_in_navigation(scene, bar);
    // Contents begin at the top.
    scene.edit_component(bar, |bar: &mut Scrollbar| bar.value = 1.0);
    bar
}

/// Contents follow the selection by themselves, so scrollbars would only be in the way.
fn skip_in_navigation(scene: &mut Scene, bar: ObjectId) {
    scene.edit_component(bar, |bar: &mut Scrollbar| {
        bar.navigation = NavigationMode::None;
    });
}

const SCROLLBAR_WIDTH: f32 = 12.0;

/// At the top of its parent, and as wide.
fn content(height: f32) -> RectTransform {
    RectTransform {
        anchor_min: vec2(0.0, 1.0),
        anchor_max: Vec2::ONE,
        pivot: vec2(0.0, 1.0),
        anchored_position: Vec2::ZERO,
        size_delta: vec2(0.0, height),
    }
}

fn scroll_view(scene: &mut Scene, parent: Option<ObjectId>, name: &str) -> ObjectId {
    let rect = RectTransform::with_size(200.0, 200.0);
    let background = image(BuiltinSprite::Panel, Color::WHITE.with_alpha(0.4));
    let components = (ScrollRect::default(), background);
    let view = add_element(scene, parent, name, rect, components);
    let rect = inside(0.0, SCROLLBAR_WIDTH, SCROLLBAR_WIDTH, 0.0);
    let viewport = add_element(scene, Some(view), "Viewport", rect, RectMask2D::default());
    let content = add_element(scene, Some(viewport), "Content", content(300.0), ());
    let rect = RectTransform {
        anchor_min: Vec2::ZERO,
        anchor_max: vec2(1.0, 0.0),
        pivot: Vec2::ZERO,
        anchored_position: Vec2::ZERO,
        size_delta: vec2(-SCROLLBAR_WIDTH, SCROLLBAR_WIDTH),
    };
    let direction = FillDirection::LeftToRight;
    let horizontal = scrollbar(scene, Some(view), "Scrollbar Horizontal", rect, direction);
    skip_in_navigation(scene, horizontal);
    let vertical = vertical_scrollbar(scene, view, SCROLLBAR_WIDTH);
    scene.edit_component(view, |scroll: &mut ScrollRect| {
        scroll.content = ObjectReference::new(Some(content));
        scroll.viewport = ObjectReference::new(Some(viewport));
        scroll.horizontal_scrollbar = ObjectReference::new(Some(horizontal));
        scroll.vertical_scrollbar = ObjectReference::new(Some(vertical));
    });
    view
}

fn input_field(scene: &mut Scene, parent: Option<ObjectId>, name: &str) -> ObjectId {
    let rect = RectTransform::with_size(160.0, 30.0);
    let components = (
        InputField::default(),
        image(BuiltinSprite::Panel, Color::WHITE),
    );
    let field = add_element(scene, parent, name, rect, components);
    let area = inside(8.0, 8.0, 5.0, 5.0);
    let hint = Text {
        color: Color::new(0.2, 0.2, 0.2).with_alpha(0.5),
        font_style: FontStyle::Italic,
        ..label("Enter text...", TextAnchor::MiddleLeft)
    };
    let hint = add_element(scene, Some(field), "Placeholder", area, hint);
    let text = label("", TextAnchor::MiddleLeft);
    let text = add_element(scene, Some(field), "Text", area, text);
    scene.edit_component(field, |field: &mut InputField| {
        field.text_component = ObjectReference::new(Some(text));
        field.placeholder = ObjectReference::new(Some(hint));
    });
    field
}

fn dropdown(scene: &mut Scene, parent: Option<ObjectId>, name: &str) -> ObjectId {
    let white = || image(BuiltinSprite::Panel, Color::WHITE);
    let rect = RectTransform::with_size(160.0, 30.0);
    let dropdown = add_element(scene, parent, name, rect, (Dropdown::default(), white()));
    let caption = label("Option A", TextAnchor::MiddleLeft);
    let area = inside(10.0, 25.0, 4.0, 4.0);
    let caption = add_element(scene, Some(dropdown), "Label", area, caption);
    let right = RectTransform {
        anchor_min: vec2(1.0, 0.5),
        anchor_max: vec2(1.0, 0.5),
        anchored_position: vec2(-14.0, 0.0),
        size_delta: vec2(9.0, 7.0),
        ..Default::default()
    };
    let arrow = image(BuiltinSprite::Triangle, Color::new(0.2, 0.2, 0.2));
    let arrow = add_element(scene, Some(dropdown), "Arrow", right, arrow);
    scene.edit_component(arrow, |transform: &mut Transform| {
        transform.rotation.z = 180.0;
    });

    let below = RectTransform {
        anchor_min: Vec2::ZERO,
        anchor_max: vec2(1.0, 0.0),
        pivot: vec2(0.5, 1.0),
        anchored_position: vec2(0.0, -2.0),
        size_delta: vec2(0.0, 150.0),
    };
    let scroll = ScrollRect {
        horizontal: false,
        movement_type: MovementType::Clamped,
        ..Default::default()
    };
    let template = add_element(scene, Some(dropdown), "Template", below, (scroll, white()));
    let rect = inside(4.0, 4.0, 4.0, 4.0);
    let viewport = add_element(
        scene,
        Some(template),
        "Viewport",
        rect,
        RectMask2D::default(),
    );
    let group = VerticalLayoutGroup {
        control_child_width: true,
        control_child_height: false,
        expand_child_width: true,
        expand_child_height: false,
        ..Default::default()
    };
    let fitter = ContentSizeFitter {
        fit_width: false,
        fit_height: true,
    };
    let content = add_element(
        scene,
        Some(viewport),
        "Content",
        content(24.0),
        (group, fitter),
    );
    let rect = RectTransform::with_size(0.0, 24.0);
    let item = add_element(scene, Some(content), "Item", rect, Toggle::default());
    let rect = RectTransform::stretched(0.0);
    let background = add_element(scene, Some(item), "Item Background", rect, white());
    let left = RectTransform {
        anchor_min: vec2(0.0, 0.5),
        anchor_max: vec2(0.0, 0.5),
        anchored_position: vec2(11.0, 0.0),
        size_delta: vec2(14.0, 14.0),
        ..Default::default()
    };
    let dark = image(BuiltinSprite::Checkmark, Color::new(0.2, 0.2, 0.2));
    let checkmark = add_element(scene, Some(item), "Item Checkmark", left, dark);
    let text = label("Option", TextAnchor::MiddleLeft);
    let area = inside(22.0, 4.0, 0.0, 0.0);
    add_element(scene, Some(item), "Item Label", area, text);
    scene.edit_component(item, |toggle: &mut Toggle| {
        toggle.checkmark = ObjectReference::new(Some(checkmark));
        toggle.target_graphic = ObjectReference::new(Some(background));
    });
    let bar = vertical_scrollbar(scene, template, 0.0);
    scene.edit_component(template, |scroll: &mut ScrollRect| {
        scroll.content = ObjectReference::new(Some(content));
        scroll.viewport = ObjectReference::new(Some(viewport));
        scroll.vertical_scrollbar = ObjectReference::new(Some(bar));
    });
    scene.set_active(template, false);
    scene.edit_component(dropdown, |dropdown: &mut Dropdown| {
        dropdown.template = ObjectReference::new(Some(template));
        dropdown.caption_text = ObjectReference::new(Some(caption));
        dropdown.options = "Option A\nOption B\nOption C".to_owned();
    });
    dropdown
}

/// Creates an element of a user interface as the last child of `parent`.
pub(crate) fn add_element(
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
