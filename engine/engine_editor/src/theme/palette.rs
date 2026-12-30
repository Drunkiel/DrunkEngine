//! Every colour of the editor.
//!
//! From the back to the front: [`APP_BACKGROUND`] between the windows, [`WINDOW`],
//! [`SECTION`] for headers in a window, and [`INPUT`] for what can be edited.

use egui::Color32;

const fn gray(value: u8) -> Color32 {
    Color32::from_gray(value)
}

/// Menu bar, status bar and the gaps between docked windows.
pub const APP_BACKGROUND: Color32 = gray(0x17);
pub const WINDOW: Color32 = gray(0x2a);
/// Headers of sections, and boxes that stand out from a window.
pub const SECTION: Color32 = gray(0x36);
pub const SECTION_HOVERED: Color32 = gray(0x3e);
/// Every other row of a list, and rows below the pointer.
pub const ROW_ALTERNATE: Color32 = gray(0x31);
/// Lines between areas of the same window.
pub const BORDER: Color32 = gray(0x1e);
/// Lines that have to be seen at once, between a sidebar and the content.
pub const DIVIDER: Color32 = gray(0x54);
/// Background of text fields and numbers.
pub const INPUT: Color32 = gray(0x1c);
/// Lists that belong to a window but are apart from its content, for example folders.
pub const SIDEBAR: Color32 = gray(0x20);
/// Menus and dialogs.
pub const POPUP: Color32 = gray(0x24);

/// Selected items.
pub const HIGHLIGHT: Color32 = Color32::from_rgb(0x2b, 0x54, 0x7e);
/// Small marks of what is active: the focused tab, the chosen tool.
pub const ACCENT: Color32 = Color32::from_rgb(0x5a, 0xa9, 0xf5);
/// Outline of selected objects in the scene, and marks where a drag would drop.
pub const SELECTION_OUTLINE: Color32 = Color32::from_rgb(0xff, 0x8c, 0x1a);

pub const TEXT: Color32 = gray(0xc8);
pub const TEXT_STRONG: Color32 = gray(0xec);
pub const TEXT_WEAK: Color32 = gray(0x90);
pub const WARNING: Color32 = Color32::from_rgb(0xff, 0xc1, 0x4d);
pub const ERROR: Color32 = Color32::from_rgb(0xff, 0x70, 0x5c);

pub const AXIS_X: Color32 = Color32::from_rgb(0xf0, 0x5b, 0x5b);
pub const AXIS_Y: Color32 = Color32::from_rgb(0x8f, 0xd0, 0x3a);
pub const AXIS_Z: Color32 = Color32::from_rgb(0x4b, 0x94, 0xf5);

/// The colours of icons tell what something belongs to.
pub mod kind {
    use egui::Color32;

    /// Plain objects and things without a kind of their own.
    pub const NEUTRAL: Color32 = super::gray(0xb4);
    /// Meshes and other 3D things.
    pub const THREE_D: Color32 = Color32::from_rgb(0xf0, 0x9a, 0x62);
    /// Sprites and images.
    pub const TWO_D: Color32 = Color32::from_rgb(0x6c, 0xb4, 0xf2);
    /// Prefabs, and objects that come from them.
    pub const PREFAB: Color32 = Color32::from_rgb(0x78, 0xa8, 0xff);
    /// Cameras and lights.
    pub const VIEW: Color32 = Color32::from_rgb(0xf0, 0xce, 0x5e);
    /// User interfaces of the game.
    pub const UI: Color32 = Color32::from_rgb(0xb8, 0x9a, 0xf2);
    /// The same green as the outlines of colliders in the Scene window.
    pub const PHYSICS: Color32 = Color32::from_rgb(0x86, 0xd8, 0x84);
    pub const SOUND: Color32 = Color32::from_rgb(0xf5, 0xa9, 0x4c);
    pub const ANIMATION: Color32 = Color32::from_rgb(0xf2, 0x7e, 0xd2);
    pub const SCRIPT: Color32 = Color32::from_rgb(0x5c, 0xd0, 0xc4);
    pub const INPUT: Color32 = Color32::from_rgb(0xf0, 0x86, 0xa8);
    pub const FOLDER: Color32 = Color32::from_rgb(0x9a, 0xb0, 0xc8);
}

pub(super) const BUTTON: Color32 = gray(0x40);
pub(super) const BUTTON_HOVERED: Color32 = gray(0x4e);
pub(super) const BUTTON_PRESSED: Color32 = Color32::from_rgb(0x30, 0x62, 0x94);
pub(super) const OUTLINE: Color32 = gray(0x4c);
/// Handles of scroll bars, and the rails of sliders.
pub(super) const HANDLE: Color32 = gray(0x5a);
pub(super) const HANDLE_HOVERED: Color32 = gray(0x78);
