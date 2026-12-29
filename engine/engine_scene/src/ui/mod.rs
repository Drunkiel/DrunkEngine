//! Components of the user interface of a game.
//!
//! A [`Canvas`] and everything below it form a user interface. Its elements have a
//! [`RectTransform`], which decides where they are; the position in their
//! [`Transform`](crate::components::Transform) has no effect. One unit of a canvas is a
//! pixel, unless a [`CanvasScaler`] changes that. X points right and Y up.

pub mod events;
mod layout;
mod text;

use bevy_ecs::component::Component;
use bevy_reflect::{Reflect, std_traits::ReflectDefault};
use glam::{Vec2, vec2};

use crate::{
    ObjectReference, RequiredComponent,
    assets::{DEFAULT_SORTING_LAYER, FontReference, SpriteReference},
    components::{Color, WithAlpha},
    sprites::SortingLayerName,
};

pub(crate) use layout::place_canvas;
pub use layout::{
    Element, Layout, canvas_of, is_element, is_in_layout_group, layout_canvas, screen_matrix,
};
pub use text::{GlyphImage, TextCache};
pub(crate) use text::{TextSystem, glyph_size, glyph_size_in_world};

pub const CANVAS: &str = "engine.canvas";
pub const RECT_TRANSFORM: &str = "engine.rect_transform";
const IMAGE: &str = "engine.image";
pub const BUTTON: &str = "engine.button";
pub const SLIDER: &str = "engine.slider";
pub const TOGGLE: &str = "engine.toggle";

/// Attribute of text fields that can have several lines.
#[derive(Clone, Copy, Debug, Reflect)]
pub struct Multiline;

/// Places an element relative to a rectangle within its parent.
///
/// The anchors are two corners in the parent, from (0, 0) at the bottom left to (1, 1).
/// If they are the same, the element keeps its size. If not, it grows with the parent.
#[derive(Component, Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct RectTransform {
    pub anchor_min: Vec2,
    pub anchor_max: Vec2,
    /// The point of the element that is placed, and that it turns around.
    pub pivot: Vec2,
    /// The pivot relative to the same point between the anchors.
    pub anchored_position: Vec2,
    /// How much larger the element is than the rectangle of the anchors.
    pub size_delta: Vec2,
}

impl Default for RectTransform {
    fn default() -> Self {
        Self {
            anchor_min: Vec2::splat(0.5),
            anchor_max: Vec2::splat(0.5),
            pivot: Vec2::splat(0.5),
            anchored_position: Vec2::ZERO,
            size_delta: vec2(100.0, 100.0),
        }
    }
}

impl RectTransform {
    pub fn with_size(width: f32, height: f32) -> Self {
        Self {
            size_delta: vec2(width, height),
            ..Self::default()
        }
    }

    /// Fills the parent, except for a margin.
    pub fn stretched(margin: f32) -> Self {
        Self {
            anchor_min: Vec2::ZERO,
            anchor_max: Vec2::ONE,
            size_delta: Vec2::splat(-2.0 * margin),
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub enum RenderMode {
    /// In front of everything, as large as the screen.
    #[default]
    ScreenSpace,
    /// An object in the world, for example a health bar above a character.
    WorldSpace,
}

/// The root of a user interface.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct Canvas {
    pub render_mode: RenderMode,
    /// Only in the world, where sprites and canvases are sorted together.
    #[reflect(@SortingLayerName)]
    pub sorting_layer: String,
    /// Higher ones are in front.
    pub order_in_layer: i32,
}

impl Default for Canvas {
    fn default() -> Self {
        Self {
            render_mode: RenderMode::default(),
            sorting_layer: DEFAULT_SORTING_LAYER.to_owned(),
            order_in_layer: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub enum ScaleMode {
    /// Elements have the same number of pixels on every screen.
    #[default]
    ConstantPixelSize,
    /// Elements grow with the screen.
    ScaleWithScreenSize,
}

/// Changes how large the elements of a canvas on the screen are.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct CanvasScaler {
    pub ui_scale_mode: ScaleMode,
    /// Pixels per unit, with a constant size.
    #[reflect(@0.01..=100.0_f32)]
    pub scale_factor: f32,
    /// The size of the screen for which the interface is made.
    pub reference_resolution: Vec2,
    /// 0 follows the width of the screen, 1 its height.
    #[reflect(@0.0..=1.0_f32)]
    pub match_width_or_height: f32,
}

impl Default for CanvasScaler {
    fn default() -> Self {
        Self {
            ui_scale_mode: ScaleMode::default(),
            scale_factor: 1.0,
            reference_resolution: vec2(1920.0, 1080.0),
            match_width_or_height: 0.0,
        }
    }
}

impl CanvasScaler {
    /// Pixels per unit on a screen of this size.
    pub fn scale(&self, screen: Vec2) -> f32 {
        let scale = match self.ui_scale_mode {
            ScaleMode::ConstantPixelSize => self.scale_factor,
            ScaleMode::ScaleWithScreenSize => {
                let ratio = screen / self.reference_resolution.max(Vec2::ONE);
                // Between the logarithms, so that twice and half as large cancel out.
                let ratio = ratio.max(Vec2::splat(1e-4)).map(f32::log2);
                let balance = self.match_width_or_height.clamp(0.0, 1.0);
                (ratio.x + (ratio.y - ratio.x) * balance).exp2()
            }
        };
        scale.clamp(1e-3, 1e3)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub enum ImageType {
    #[default]
    Simple,
    /// The border of the sprite keeps its size.
    Sliced,
    /// Repeats the sprite.
    Tiled,
    /// Shows a part of the sprite, for example in a health bar.
    Filled,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub enum FillDirection {
    #[default]
    LeftToRight,
    RightToLeft,
    BottomToTop,
    TopToBottom,
}

impl FillDirection {
    pub(crate) fn is_vertical(self) -> bool {
        matches!(self, Self::BottomToTop | Self::TopToBottom)
    }

    /// Whether it starts at the right or at the top.
    pub(crate) fn is_reversed(self) -> bool {
        matches!(self, Self::RightToLeft | Self::TopToBottom)
    }
}

/// Draws a sprite, or a plain rectangle without one.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct Image {
    pub sprite: SpriteReference,
    #[reflect(@WithAlpha)]
    pub color: Color,
    pub image_type: ImageType,
    /// Does not stretch the sprite, if the type is simple or filled.
    pub preserve_aspect: bool,
    pub fill_direction: FillDirection,
    #[reflect(@0.0..=1.0_f32)]
    pub fill_amount: f32,
    /// Whether it is an obstacle for the pointer. What is behind it cannot be clicked.
    pub raycast_target: bool,
}

impl Default for Image {
    fn default() -> Self {
        Self {
            sprite: SpriteReference::default(),
            color: Color::WHITE,
            image_type: ImageType::default(),
            preserve_aspect: false,
            fill_direction: FillDirection::default(),
            fill_amount: 1.0,
            raycast_target: true,
        }
    }
}

/// A place within a rectangle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub enum TextAnchor {
    #[default]
    UpperLeft,
    UpperCenter,
    UpperRight,
    MiddleLeft,
    MiddleCenter,
    MiddleRight,
    LowerLeft,
    LowerCenter,
    LowerRight,
}

impl TextAnchor {
    /// From (0, 0) at the top left to (1, 1).
    pub(crate) fn factors(self) -> Vec2 {
        let index = self as u8;
        vec2(f32::from(index % 3), f32::from(index / 3)) / 2.0
    }
}

/// Draws text.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct Text {
    #[reflect(@Multiline)]
    pub text: String,
    pub font: FontReference,
    #[reflect(@1.0..=1000.0_f32)]
    pub font_size: f32,
    #[reflect(@WithAlpha)]
    pub color: Color,
    pub alignment: TextAnchor,
    /// Relative to the height of the font.
    #[reflect(@0.0..=10.0_f32)]
    pub line_spacing: f32,
    /// Starts a new line where the element ends.
    pub wrap: bool,
    /// Whether it is an obstacle for the pointer.
    pub raycast_target: bool,
}

impl Default for Text {
    fn default() -> Self {
        Self {
            text: "New Text".to_owned(),
            font: FontReference::default(),
            font_size: 24.0,
            color: Color::new(0.2, 0.2, 0.2),
            alignment: TextAnchor::default(),
            line_spacing: 1.0,
            wrap: true,
            raycast_target: true,
        }
    }
}

/// Hides the parts of the elements below that are outside of this one.
#[derive(Component, Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(Default)]
pub struct RectMask2D {
    /// Moves the edges of the mask inwards.
    pub padding: f32,
}

/// Places the elements directly below side by side, or below each other.
macro_rules! layout_group {
    ($(#[$attribute:meta])* $name:ident) => {
        $(#[$attribute])*
        #[derive(Component, Clone, Debug, PartialEq, Reflect)]
        #[reflect(Default)]
        pub struct $name {
            pub padding_left: f32,
            pub padding_right: f32,
            pub padding_top: f32,
            pub padding_bottom: f32,
            pub spacing: f32,
            pub child_alignment: TextAnchor,
            /// Gives elements the width that they prefer, instead of their own.
            pub control_child_width: bool,
            pub control_child_height: bool,
            /// Distributes free space among the elements.
            pub expand_child_width: bool,
            pub expand_child_height: bool,
        }

        impl Default for $name {
            fn default() -> Self {
                Self {
                    padding_left: 0.0,
                    padding_right: 0.0,
                    padding_top: 0.0,
                    padding_bottom: 0.0,
                    spacing: 0.0,
                    child_alignment: TextAnchor::UpperLeft,
                    control_child_width: false,
                    control_child_height: false,
                    expand_child_width: true,
                    expand_child_height: true,
                }
            }
        }
    };
}

layout_group! {
    /// Places the elements directly below it side by side.
    HorizontalLayoutGroup
}
layout_group! {
    /// Places the elements directly below it under each other.
    VerticalLayoutGroup
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub enum GridConstraint {
    /// As many columns as fit.
    #[default]
    Flexible,
    FixedColumnCount,
    FixedRowCount,
}

/// Places the elements directly below it in cells of the same size, row by row.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct GridLayoutGroup {
    pub padding_left: f32,
    pub padding_right: f32,
    pub padding_top: f32,
    pub padding_bottom: f32,
    pub cell_size: Vec2,
    pub spacing: Vec2,
    pub child_alignment: TextAnchor,
    pub constraint: GridConstraint,
    #[reflect(@1..=1000_i32)]
    pub constraint_count: i32,
}

impl Default for GridLayoutGroup {
    fn default() -> Self {
        Self {
            padding_left: 0.0,
            padding_right: 0.0,
            padding_top: 0.0,
            padding_bottom: 0.0,
            cell_size: vec2(100.0, 100.0),
            spacing: Vec2::ZERO,
            child_alignment: TextAnchor::UpperLeft,
            constraint: GridConstraint::default(),
            constraint_count: 2,
        }
    }
}

/// Changes how layout groups treat an element. Sizes below zero have no effect.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct LayoutElement {
    pub ignore_layout: bool,
    pub min_width: f32,
    pub min_height: f32,
    pub preferred_width: f32,
    pub preferred_height: f32,
    /// The share of the free space that the element gets.
    pub flexible_width: f32,
    pub flexible_height: f32,
}

impl Default for LayoutElement {
    fn default() -> Self {
        Self {
            ignore_layout: false,
            min_width: -1.0,
            min_height: -1.0,
            preferred_width: -1.0,
            preferred_height: -1.0,
            flexible_width: -1.0,
            flexible_height: -1.0,
        }
    }
}

/// Makes an element as large as its contents.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct ContentSizeFitter {
    pub fit_width: bool,
    pub fit_height: bool,
}

impl Default for ContentSizeFitter {
    fn default() -> Self {
        Self {
            fit_width: false,
            fit_height: true,
        }
    }
}

/// Which elements the keyboard or a gamepad can go to from an element.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub enum NavigationMode {
    /// The closest one in every direction.
    #[default]
    Automatic,
    None,
    /// Only to the left and right.
    Horizontal,
    /// Only up and down.
    Vertical,
}

/// What an element that reacts to the player looks like and where the selection goes from
/// it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Selectable {
    pub interactable: bool,
    /// Multiplied with the color of the image.
    pub normal_color: Color,
    /// While the pointer is over it.
    pub highlighted_color: Color,
    pub pressed_color: Color,
    /// While the keyboard or a gamepad would use it.
    pub selected_color: Color,
    pub disabled_color: Color,
    /// How many seconds a change of the color takes.
    pub fade_duration: f32,
    /// The image that changes its color. Empty for that of the same object.
    pub target_graphic: ObjectReference,
    pub navigation: NavigationMode,
}

impl Default for Selectable {
    fn default() -> Self {
        Self {
            interactable: true,
            normal_color: Color::WHITE,
            highlighted_color: Color::new(0.9, 0.9, 0.9),
            pressed_color: Color::new(0.7, 0.7, 0.7),
            selected_color: Color::new(0.85, 0.92, 1.0),
            disabled_color: Color::new(0.78, 0.78, 0.78).with_alpha(0.5),
            fade_duration: 0.1,
            target_graphic: ObjectReference::default(),
            navigation: NavigationMode::default(),
        }
    }
}

/// Adds the fields of [`Selectable`] to a component, so that all of them are in one list in
/// the Inspector and in scene files.
macro_rules! selectable {
    ($(#[$attribute:meta])* $name:ident {
        $($(#[$field_attribute:meta])* $field:ident: $type:ty = $default:expr,)*
    }) => {
        $(#[$attribute])*
        #[derive(Component, Clone, Debug, PartialEq, Reflect)]
        #[reflect(Default)]
        pub struct $name {
            pub interactable: bool,
            #[reflect(@WithAlpha)]
            pub normal_color: Color,
            #[reflect(@WithAlpha)]
            pub highlighted_color: Color,
            #[reflect(@WithAlpha)]
            pub pressed_color: Color,
            #[reflect(@WithAlpha)]
            pub selected_color: Color,
            #[reflect(@WithAlpha)]
            pub disabled_color: Color,
            #[reflect(@0.0..=10.0_f32)]
            pub fade_duration: f32,
            #[reflect(@RequiredComponent(IMAGE))]
            pub target_graphic: ObjectReference,
            pub navigation: NavigationMode,
            $($(#[$field_attribute])* pub $field: $type,)*
        }

        impl Default for $name {
            fn default() -> Self {
                let selectable = Selectable::default();
                Self {
                    interactable: selectable.interactable,
                    normal_color: selectable.normal_color,
                    highlighted_color: selectable.highlighted_color,
                    pressed_color: selectable.pressed_color,
                    selected_color: selectable.selected_color,
                    disabled_color: selectable.disabled_color,
                    fade_duration: selectable.fade_duration,
                    target_graphic: selectable.target_graphic,
                    navigation: selectable.navigation,
                    $($field: $default,)*
                }
            }
        }

        impl $name {
            pub fn selectable(&self) -> Selectable {
                Selectable {
                    interactable: self.interactable,
                    normal_color: self.normal_color,
                    highlighted_color: self.highlighted_color,
                    pressed_color: self.pressed_color,
                    selected_color: self.selected_color,
                    disabled_color: self.disabled_color,
                    fade_duration: self.fade_duration,
                    target_graphic: self.target_graphic,
                    navigation: self.navigation,
                }
            }
        }
    };
}

selectable! {
    /// Calls methods of scripts when the player clicks it.
    Button {
        on_click: EventCalls = EventCalls::default(),
    }
}

selectable! {
    /// Lets the player choose a value by moving a handle.
    Slider {
        min_value: f32 = 0.0,
        max_value: f32 = 1.0,
        value: f32 = 0.0,
        whole_numbers: bool = false,
        direction: FillDirection = FillDirection::default(),
        /// Its anchors follow the value.
        #[reflect(@RequiredComponent(RECT_TRANSFORM))]
        fill_rect: ObjectReference = ObjectReference::default(),
        /// Its anchors follow the value.
        #[reflect(@RequiredComponent(RECT_TRANSFORM))]
        handle_rect: ObjectReference = ObjectReference::default(),
        on_value_changed: EventCalls = EventCalls::default(),
    }
}

selectable! {
    /// Shows an element only while it is on. Clicking it turns it on and off.
    Toggle {
        is_on: bool = true,
        #[reflect(@RequiredComponent(RECT_TRANSFORM))]
        checkmark: ObjectReference = ObjectReference::default(),
        on_value_changed: EventCalls = EventCalls::default(),
    }
}

impl Slider {
    /// The value from 0 to 1.
    pub fn normalized_value(&self) -> f32 {
        let value = if self.whole_numbers {
            self.value.round()
        } else {
            self.value
        };
        let range = self.max_value - self.min_value;
        if range == 0.0 {
            return 0.0;
        }
        ((value - self.min_value) / range).clamp(0.0, 1.0)
    }

    /// The value for a number from 0 to 1.
    pub(crate) fn value_at(&self, normalized: f32) -> f32 {
        let value = self.min_value + (self.max_value - self.min_value) * normalized.clamp(0.0, 1.0);
        if self.whole_numbers {
            value.round()
        } else {
            value
        }
    }
}

/// The value that a method is called with.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(Default)]
pub enum EventArgument {
    /// The method has no parameter.
    #[default]
    None,
    /// The value of the control, for example that of a slider.
    Value,
    Bool(bool),
    Integer(i32),
    Number(f32),
    Text(String),
}

/// A method that is called when something happens.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(Default)]
pub struct EventCall {
    pub target: ObjectReference,
    /// The name of a class of scripts, or [`EventCall::GAME_OBJECT`].
    pub class: String,
    pub method: String,
    pub argument: EventArgument,
}

impl EventCall {
    /// Stands for the object itself instead of one of its scripts.
    pub const GAME_OBJECT: &str = "GameObject";
}

/// The methods that are called when something happens, in this order.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(Default)]
pub struct EventCalls(pub Vec<EventCall>);
