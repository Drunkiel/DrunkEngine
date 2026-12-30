//! Look of the editor: names and arrangement as in Unity, panels and colours as in Godot.
//!
//! - [`palette`] has all colours, [`icons`] all icons, and [`widgets`] what windows are
//!   made of. They are available here directly, too, except for the icons.
//! - [`apply`] sets the look for all of egui, so ordinary widgets in tools and extensions
//!   match without any extra code.
//!
//! To change how the editor looks, change it here. Windows should not have colours,
//! heights or margins of their own.

pub mod icons;
pub mod palette;
pub mod widgets;

use std::sync::Arc;

use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin,
    Shadow, Stroke, TextFormat, TextStyle, Theme, Visuals,
    style::{ScrollStyle, WidgetVisuals, Widgets},
    text::LayoutJob,
    vec2,
};

pub use palette::{
    ACCENT, APP_BACKGROUND, AXIS_X, AXIS_Y, AXIS_Z, BORDER, DIVIDER, ERROR, HIGHLIGHT, INPUT,
    POPUP, ROW_ALTERNATE, SECTION, SELECTION_OUTLINE, SIDEBAR, TEXT, TEXT_STRONG, TEXT_WEAK,
    WARNING, WINDOW, kind,
};
use palette::{BUTTON, BUTTON_HOVERED, BUTTON_PRESSED, HANDLE, HANDLE_HOVERED, OUTLINE};
pub use widgets::*;

/// The distance that all others are made of.
pub const SPACE: f32 = 6.0;
/// The height of rows in lists.
pub const ROW_HEIGHT: f32 = 22.0;
/// The radius of corners.
pub const CORNER: f32 = 4.0;
pub const TEXT_SIZE: f32 = 13.0;

const TAB_HEIGHT: f32 = 28.0;
/// Space at the sides of the title of a tab, given by the docking library.
const TAB_PADDING: f32 = 8.0;
/// Space between the edge of a window and its content.
const CONTENT_MARGIN: i8 = 6;
/// The gaps between docked windows.
const GAP: f32 = 5.0;
const BOLD: &str = "Inter SemiBold";

/// Sets the fonts and style. Call once, before the first frame.
pub fn apply(ctx: &Context) {
    ctx.set_fonts(fonts());
    // The theme has no light variant, so do not follow the system setting.
    ctx.set_theme(Theme::Dark);
    ctx.style_mut_of(Theme::Dark, |style| {
        for (text_style, font) in &mut style.text_styles {
            font.size = match text_style {
                TextStyle::Small => 11.0,
                TextStyle::Heading => 17.0,
                _ => TEXT_SIZE,
            };
            if *text_style == TextStyle::Heading {
                *font = bold(font.size);
            }
        }

        style.visuals = visuals();

        let spacing = &mut style.spacing;
        spacing.item_spacing = vec2(SPACE, 4.0);
        spacing.button_padding = vec2(10.0, 3.0);
        spacing.interact_size = vec2(36.0, 22.0);
        spacing.indent = 16.0;
        spacing.icon_width = 15.0;
        spacing.icon_width_inner = 9.0;
        spacing.menu_margin = Margin::same(5);
        spacing.window_margin = Margin::same(CONTENT_MARGIN);
        spacing.scroll = ScrollStyle {
            bar_width: 8.0,
            // Large enough to be found and grabbed in long lists.
            handle_min_length: 28.0,
            bar_inner_margin: 3.0,
            bar_outer_margin: 1.0,
            ..ScrollStyle::solid()
        };
    });
}

/// The bold variant of the font of the editor.
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

fn fonts() -> FontDefinitions {
    use engine_scene::engine_assets::{DEFAULT_FONT, DEFAULT_FONT_BOLD};
    const REGULAR: &str = "Inter";
    let mut fonts = FontDefinitions::default();
    for (name, data) in [(REGULAR, DEFAULT_FONT), (BOLD, DEFAULT_FONT_BOLD)] {
        let data = FontData::from_static(data);
        fonts.font_data.insert(name.to_owned(), Arc::new(data));
    }
    // The default fonts stay as a fallback for characters Inter does not have.
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (family, name) in [
        (FontFamily::Proportional, REGULAR),
        (FontFamily::Name(BOLD.into()), BOLD),
    ] {
        let mut names = vec![name.to_owned()];
        names.extend(fallback.iter().cloned());
        fonts.families.insert(family, names);
    }
    fonts
}

fn visuals() -> Visuals {
    let widget = |bg_fill, weak_bg_fill, border, text| WidgetVisuals {
        bg_fill,
        weak_bg_fill,
        bg_stroke: border,
        corner_radius: CornerRadius::same(CORNER as u8),
        fg_stroke: Stroke::new(1.0, text),
        expansion: 0.0,
    };
    let line = |color| Stroke::new(1.0, color);
    let mut visuals = Visuals::dark();
    visuals.widgets = Widgets {
        noninteractive: widget(INPUT, WINDOW, line(BORDER), TEXT),
        inactive: widget(HANDLE, BUTTON, Stroke::NONE, TEXT_STRONG),
        hovered: widget(HANDLE_HOVERED, BUTTON_HOVERED, line(OUTLINE), TEXT_STRONG),
        active: widget(ACCENT, BUTTON_PRESSED, line(BUTTON_PRESSED), TEXT_STRONG),
        open: widget(HANDLE_HOVERED, BUTTON_HOVERED, line(OUTLINE), TEXT_STRONG),
    };
    visuals.weak_text_color = Some(TEXT_WEAK);
    visuals.selection.bg_fill = HIGHLIGHT;
    visuals.selection.stroke = line(TEXT_STRONG);
    visuals.extreme_bg_color = INPUT;
    visuals.faint_bg_color = ROW_ALTERNATE;
    visuals.warn_fg_color = WARNING;
    visuals.error_fg_color = ERROR;
    visuals.panel_fill = WINDOW;
    visuals.window_fill = POPUP;
    visuals.window_stroke = line(OUTLINE);
    visuals.window_corner_radius = CornerRadius::same(6);
    visuals.menu_corner_radius = CornerRadius::same(6);
    let shadow = Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(130),
    };
    visuals.window_shadow = shadow;
    visuals.popup_shadow = shadow;
    visuals
}

pub(crate) fn dock_style(style: &egui::Style) -> egui_dock::Style {
    let mut dock = egui_dock::Style::from_egui(style);
    // Keeps the windows apart from each other and from the edge.
    dock.dock_area_padding = Some(Margin::symmetric(GAP as i8, 0));
    dock.main_surface_border_stroke = Stroke::NONE;
    dock.separator.width = GAP;
    dock.separator.color_idle = APP_BACKGROUND;
    dock.separator.color_hovered = OUTLINE;
    dock.separator.color_dragged = ACCENT;

    dock.tab_bar.height = TAB_HEIGHT;
    dock.tab_bar.bg_fill = APP_BACKGROUND;
    dock.tab_bar.hline_color = WINDOW;
    dock.tab_bar.corner_radius = CornerRadius::ZERO;

    let tab = |fill, text_color| egui_dock::TabInteractionStyle {
        outline_color: fill,
        corner_radius: CornerRadius {
            nw: 6,
            ne: 6,
            sw: 0,
            se: 0,
        },
        bg_fill: fill,
        text_color,
    };
    let active = tab(WINDOW, TEXT_STRONG);
    let inactive = tab(APP_BACKGROUND, TEXT_WEAK);
    dock.tab.active = active.clone();
    dock.tab.active_with_kb_focus = active.clone();
    dock.tab.focused = active.clone();
    dock.tab.focused_with_kb_focus = active;
    dock.tab.inactive = inactive.clone();
    dock.tab.inactive_with_kb_focus = inactive;
    dock.tab.hovered = tab(Color32::from_gray(0x21), TEXT);
    dock.tab.spacing = 2.0;

    // The margin is added inside, so that toolbars can reach the edges.
    dock.tab.tab_body.inner_margin = Margin::ZERO;
    dock.tab.tab_body.stroke = Stroke::NONE;
    dock.tab.tab_body.corner_radius = CornerRadius {
        nw: 0,
        ne: 6,
        sw: 6,
        se: 6,
    };
    dock.tab.tab_body.bg_fill = WINDOW;
    dock
}

/// The title of a tab. The docking library decides about its colour.
pub(crate) fn tab_title(title: &str) -> LayoutJob {
    text_after_icon(title, Color32::PLACEHOLDER)
}

/// Text with room for an icon in front of it.
pub fn text_after_icon(text: &str, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let format = TextFormat::simple(FontId::proportional(TEXT_SIZE), color);
    job.append(text, icons::SIZE + SPACE, format);
    job
}

/// Frame of the bars at the top and bottom of the editor.
pub(crate) fn app_bar_frame() -> Frame {
    Frame::new()
        .fill(APP_BACKGROUND)
        .inner_margin(Margin::symmetric(8, 4))
}

pub(crate) fn content_frame(has_margin: bool) -> Frame {
    Frame::new().inner_margin(if has_margin { CONTENT_MARGIN } else { 0 })
}

/// Frame of dialogs.
pub(crate) fn dialog_frame(style: &egui::Style) -> Frame {
    Frame::popup(style).inner_margin(16)
}
