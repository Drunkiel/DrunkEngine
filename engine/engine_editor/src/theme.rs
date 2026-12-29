//! Look of the editor, modelled on the dark theme of Unity 2022.3.
//!
//! [`apply`] sets it for all of egui, so ordinary widgets in tools and
//! extensions match without any extra code. The colours are public for tools
//! that paint something themselves.

use std::{cell::Cell, rc::Rc, sync::Arc};

use egui::{
    Align, Button, Color32, Context, CornerRadius, DragValue, FontData, FontDefinitions,
    FontFamily, FontId, Frame, KeyboardShortcut, Label, Layout, Margin, Pos2, Rect, Response,
    Sense, Shadow, Shape, Stroke, TextStyle, Theme, Ui, UiBuilder, Visuals, pos2,
    style::{ScrollStyle, WidgetVisuals, Widgets},
    vec2,
};
use log::Level;

/// Menu bar, status bar and the gaps between docked windows.
pub const APP_BACKGROUND: Color32 = Color32::from_rgb(0x19, 0x19, 0x19);
/// Area behind the tabs.
pub const TAB_BAR: Color32 = Color32::from_rgb(0x28, 0x28, 0x28);
pub const WINDOW: Color32 = Color32::from_rgb(0x38, 0x38, 0x38);
/// Toolbars and the active tab, which merges with the toolbar below it.
pub const TOOLBAR: Color32 = Color32::from_rgb(0x3c, 0x3c, 0x3c);
/// Every other row of a list.
pub const ROW_ALTERNATE: Color32 = Color32::from_rgb(0x3f, 0x3f, 0x3f);
/// Lines between areas of the same window.
pub const BORDER: Color32 = Color32::from_rgb(0x23, 0x23, 0x23);
/// Background of text fields.
pub const INPUT: Color32 = Color32::from_rgb(0x2a, 0x2a, 0x2a);
/// Selected items and the line on the focused tab.
pub const HIGHLIGHT: Color32 = Color32::from_rgb(0x2c, 0x5d, 0x87);
/// Outline of selected objects in the scene, and marks where a drag would drop.
pub const SELECTION_OUTLINE: Color32 = Color32::from_rgb(0xff, 0x8c, 0x1a);
pub const AXIS_X: Color32 = Color32::from_rgb(0xe0, 0x4f, 0x3c);
pub const AXIS_Y: Color32 = Color32::from_rgb(0x8f, 0xd0, 0x3a);
pub const AXIS_Z: Color32 = Color32::from_rgb(0x3f, 0x82, 0xe6);
pub const TEXT: Color32 = Color32::from_rgb(0xc4, 0xc4, 0xc4);
pub const TEXT_STRONG: Color32 = Color32::from_rgb(0xe4, 0xe4, 0xe4);
pub const TEXT_WEAK: Color32 = Color32::from_rgb(0x8c, 0x8c, 0x8c);
pub const WARNING: Color32 = Color32::from_rgb(0xff, 0xc1, 0x07);
pub const ERROR: Color32 = Color32::from_rgb(0xff, 0x6e, 0x40);

const BUTTON: Color32 = Color32::from_rgb(0x58, 0x58, 0x58);
const BUTTON_HOVERED: Color32 = Color32::from_rgb(0x67, 0x67, 0x67);
const BUTTON_PRESSED: Color32 = Color32::from_rgb(0x46, 0x60, 0x7c);
const BUTTON_BORDER: Color32 = Color32::from_rgb(0x30, 0x30, 0x30);
const TOOLBAR_HOVERED: Color32 = Color32::from_rgb(0x46, 0x46, 0x46);
const TOOLBAR_CHECKED: Color32 = Color32::from_rgb(0x50, 0x50, 0x50);

const TEXT_SIZE: f32 = 12.0;
const TAB_HEIGHT: f32 = 20.0;
const TOOLBAR_HEIGHT: f32 = 21.0;
/// Space between the edge of a window and its content.
const CONTENT_MARGIN: i8 = 4;
/// Room for the check mark of menu items.
const MENU_ITEM_PADDING: f32 = 20.0;
const ICON_SIZE: f32 = 14.0;

/// Sets the fonts and style. Call once, before the first frame.
pub fn apply(ctx: &Context) {
    ctx.set_fonts(fonts());
    // The theme has no light variant, so do not follow the system setting.
    ctx.set_theme(Theme::Dark);
    ctx.style_mut_of(Theme::Dark, |style| {
        for (text_style, font) in &mut style.text_styles {
            font.size = match text_style {
                TextStyle::Small => 10.0,
                TextStyle::Heading => 14.0,
                _ => TEXT_SIZE,
            };
        }

        style.visuals = visuals();

        let spacing = &mut style.spacing;
        spacing.item_spacing = vec2(4.0, 3.0);
        spacing.button_padding = vec2(7.0, 1.0);
        spacing.interact_size = vec2(32.0, 18.0);
        spacing.indent = 14.0;
        spacing.icon_width = 14.0;
        spacing.icon_width_inner = 8.0;
        spacing.menu_margin = Margin::same(3);
        spacing.window_margin = Margin::same(CONTENT_MARGIN);
        spacing.scroll = ScrollStyle {
            bar_width: 8.0,
            bar_inner_margin: 2.0,
            bar_outer_margin: 2.0,
            ..ScrollStyle::solid()
        };
    });
}

fn fonts() -> FontDefinitions {
    const INTER: &str = "Inter";
    let mut fonts = FontDefinitions::default();
    let data = FontData::from_static(engine_scene::engine_assets::DEFAULT_FONT);
    fonts.font_data.insert(INTER.to_owned(), Arc::new(data));
    // The default fonts stay as a fallback for characters Inter does not have.
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, INTER.to_owned());
    fonts
}

fn visuals() -> Visuals {
    let widget = |weak_bg_fill, border, text| WidgetVisuals {
        bg_fill: INPUT,
        weak_bg_fill,
        bg_stroke: Stroke::new(1.0, border),
        corner_radius: CornerRadius::same(3),
        fg_stroke: Stroke::new(1.0, text),
        expansion: 0.0,
    };
    let mut visuals = Visuals::dark();
    visuals.widgets = Widgets {
        noninteractive: widget(WINDOW, BORDER, TEXT),
        inactive: widget(BUTTON, BUTTON_BORDER, TEXT_STRONG),
        hovered: widget(BUTTON_HOVERED, BUTTON_BORDER, TEXT_STRONG),
        active: widget(BUTTON_PRESSED, BUTTON_BORDER, TEXT_STRONG),
        open: widget(BUTTON_PRESSED, BUTTON_BORDER, TEXT_STRONG),
    };
    visuals.weak_text_color = Some(TEXT_WEAK);
    visuals.selection.bg_fill = HIGHLIGHT;
    visuals.selection.stroke = Stroke::new(1.0, TEXT_STRONG);
    visuals.extreme_bg_color = INPUT;
    visuals.faint_bg_color = ROW_ALTERNATE;
    visuals.warn_fg_color = WARNING;
    visuals.error_fg_color = ERROR;
    visuals.panel_fill = WINDOW;
    visuals.window_fill = WINDOW;
    visuals.window_stroke = Stroke::new(1.0, APP_BACKGROUND);
    visuals.window_corner_radius = CornerRadius::ZERO;
    visuals.menu_corner_radius = CornerRadius::ZERO;
    let shadow = Shadow {
        offset: [0, 3],
        blur: 8,
        spread: 0,
        color: Color32::from_black_alpha(110),
    };
    visuals.window_shadow = shadow;
    visuals.popup_shadow = shadow;
    visuals
}

pub(crate) fn dock_style(style: &egui::Style) -> egui_dock::Style {
    let mut dock = egui_dock::Style::from_egui(style);
    dock.separator.width = 2.0;
    dock.separator.color_idle = APP_BACKGROUND;
    dock.separator.color_hovered = APP_BACKGROUND;
    dock.separator.color_dragged = HIGHLIGHT;

    dock.tab_bar.height = TAB_HEIGHT;
    dock.tab_bar.bg_fill = TAB_BAR;
    dock.tab_bar.hline_color = BORDER;
    dock.tab_bar.corner_radius = CornerRadius::ZERO;

    let tab = |fill, text_color| egui_dock::TabInteractionStyle {
        outline_color: fill,
        corner_radius: CornerRadius {
            nw: 3,
            ne: 3,
            sw: 0,
            se: 0,
        },
        bg_fill: fill,
        text_color,
    };
    let active = tab(TOOLBAR, TEXT);
    let inactive = tab(TAB_BAR, TEXT);
    dock.tab.active = active.clone();
    dock.tab.active_with_kb_focus = active.clone();
    dock.tab.focused = active.clone();
    dock.tab.focused_with_kb_focus = active;
    dock.tab.inactive = inactive.clone();
    dock.tab.inactive_with_kb_focus = inactive;
    dock.tab.hovered = tab(Color32::from_rgb(0x30, 0x30, 0x30), TEXT);

    // The margin is added inside, so that toolbars can reach the edges.
    dock.tab.tab_body.inner_margin = Margin::ZERO;
    dock.tab.tab_body.stroke = Stroke::NONE;
    dock.tab.tab_body.corner_radius = CornerRadius::ZERO;
    dock.tab.tab_body.bg_fill = WINDOW;
    dock
}

/// Marks the tab of the focused window.
pub(crate) fn paint_focused_tab(tab: &Response) {
    let line = Rect::from_min_size(tab.rect.min, vec2(tab.rect.width(), 2.0));
    let corners = CornerRadius {
        nw: 2,
        ne: 2,
        sw: 0,
        se: 0,
    };
    // `interact_rect` excludes the part scrolled out of the tab bar.
    tab.ctx
        .layer_painter(tab.layer_id)
        .with_clip_rect(tab.interact_rect)
        .rect_filled(line, corners, HIGHLIGHT);
}

/// Frame of the bars at the top and bottom of the editor.
pub(crate) fn app_bar_frame() -> Frame {
    Frame::new()
        .fill(APP_BACKGROUND)
        .inner_margin(Margin::symmetric(4, 2))
}

pub(crate) fn content_frame(has_margin: bool) -> Frame {
    Frame::new().inner_margin(if has_margin { CONTENT_MARGIN } else { 0 })
}

/// Draws a toolbar across the top of `ui`. If `add_contents` adds nothing, the
/// toolbar takes no space.
pub(crate) fn toolbar(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    let mut rect = ui.available_rect_before_wrap();
    rect.set_height(TOOLBAR_HEIGHT);
    // Reserved now to be behind the contents, filled in if there are any.
    let background = ui.painter().add(Shape::Noop);

    let contents = rect.shrink2(vec2(f32::from(CONTENT_MARGIN), 0.0));
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(contents)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let visuals = child.visuals_mut();
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.bg_stroke = Stroke::NONE;
        widget.corner_radius = CornerRadius::ZERO;
        widget.fg_stroke.color = TEXT;
    }
    visuals.widgets.inactive.weak_bg_fill = TOOLBAR;
    visuals.widgets.hovered.weak_bg_fill = TOOLBAR_HOVERED;
    visuals.widgets.active.weak_bg_fill = TOOLBAR_CHECKED;
    visuals.widgets.open.weak_bg_fill = TOOLBAR_CHECKED;
    visuals.selection.bg_fill = TOOLBAR_CHECKED;
    visuals.selection.stroke.color = TEXT_STRONG;
    child.spacing_mut().item_spacing.x = 1.0;
    child.spacing_mut().interact_size.y = TOOLBAR_HEIGHT - 1.0;

    let start = child.cursor().min;
    add_contents(&mut child);
    if child.cursor().min == start {
        return;
    }

    let painter = ui.painter();
    painter.set(background, Shape::rect_filled(rect, 0.0, TOOLBAR));
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, BORDER),
    );
    ui.advance_cursor_after_rect(rect);
}

/// Adjusts a menu so that its items leave room for a check mark.
pub fn style_menu(ui: &mut Ui) {
    ui.spacing_mut().button_padding = vec2(MENU_ITEM_PADDING, 2.0);
    ui.spacing_mut().item_spacing.y = 0.0;
    let widgets = &mut ui.visuals_mut().widgets;
    for widget in [
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
        &mut widgets.open,
    ] {
        widget.corner_radius = CornerRadius::ZERO;
    }
    widgets.hovered.weak_bg_fill = HIGHLIGHT;
    widgets.active.weak_bg_fill = HIGHLIGHT;
    widgets.open.weak_bg_fill = HIGHLIGHT;
}

/// An item of a menu prepared with [`style_menu`].
pub fn menu_item(ui: &mut Ui, title: &str, checked: bool) -> Response {
    let response = ui.button(title);
    if checked {
        let center = pos2(
            response.rect.left() + MENU_ITEM_PADDING / 2.0,
            response.rect.center().y,
        );
        let points = [(-4.0, 0.0), (-1.0, 3.0), (4.0, -3.0)]
            .map(|(x, y)| center + vec2(x, y))
            .to_vec();
        ui.painter()
            .add(Shape::line(points, Stroke::new(1.5, TEXT_STRONG)));
    }
    response
}

/// A row with a label on the left and controls in the rest of the width.
pub fn property(ui: &mut Ui, label: &str, add_controls: impl FnOnce(&mut Ui)) {
    let label_width = (ui.available_width() * 0.4).clamp(80.0, 220.0);
    ui.horizontal(|ui| {
        let height = ui.spacing().interact_size.y;
        let (rect, _) = ui.allocate_exact_size(vec2(label_width, height), Sense::hover());
        let mut label_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        label_ui.add(Label::new(label).truncate());
        add_controls(ui);
    });
}

/// Adds a number that looks like a text field. It can be dragged and typed in.
/// Numbers that are too long for `width` are cut off.
pub fn number_field(ui: &mut Ui, field: DragValue<'_>, width: f32) -> Response {
    let field = field.custom_formatter(|value, _| short_number(value));
    number_field_as_is(ui, field, width)
}

/// What fields show if the selected objects have different values.
pub const MIXED: &str = "—";

/// Like [`number_field`], for a number that is not the same everywhere. Returns whether
/// the user has entered one, even if it is the one that `field` has already.
pub fn mixed_number_field(ui: &mut Ui, field: DragValue<'_>, width: f32) -> bool {
    let was_typed = Rc::new(Cell::new(false));
    let typed = was_typed.clone();
    let field = field
        .custom_formatter(|_, _| MIXED.to_owned())
        .custom_parser(move |text| {
            let number = text.trim().replace(',', ".").parse().ok();
            typed.set(number.is_some());
            number
        });
    let response = number_field_as_is(ui, field, width);
    response.changed() || was_typed.get()
}

fn number_field_as_is(ui: &mut Ui, field: DragValue<'_>, width: f32) -> Response {
    let size = vec2(width, ui.spacing().interact_size.y);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    child.shrink_clip_rect(rect);
    child.spacing_mut().button_padding.x = 3.0;
    let widgets = &mut child.visuals_mut().widgets;
    for widget in [
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
    ] {
        widget.weak_bg_fill = INPUT;
    }
    widgets.hovered.bg_stroke.color = BUTTON_HOVERED;
    widgets.active.bg_stroke.color = HIGHLIGHT;
    child.add_sized(size, field)
}

/// Writes a number without digits that only come from limited precision.
fn short_number(value: f64) -> String {
    // Adding zero turns -0 into 0.
    ((value * 1e5).round() / 1e5 + 0.0).to_string()
}

/// An item of a menu prepared with [`style_menu`] that does something. Closes the
/// menu and returns `true` when clicked.
pub(crate) fn menu_action(
    ui: &mut Ui,
    title: &str,
    shortcut: Option<&KeyboardShortcut>,
    enabled: bool,
) -> bool {
    let mut button = Button::new(title);
    if let Some(shortcut) = shortcut {
        button = button.shortcut_text(ui.ctx().format_shortcut(shortcut));
    }
    let clicked = ui.add_enabled(enabled, button).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlayIcon {
    Play,
    Pause,
    Step,
}

pub(crate) fn play_button(ui: &Ui, rect: Rect, icon: PlayIcon, checked: bool) -> Response {
    let response = ui.interact(rect, ui.id().with(icon as u8), Sense::click());
    let fill = if checked {
        HIGHLIGHT
    } else if response.hovered() {
        TOOLBAR_CHECKED
    } else {
        WINDOW
    };
    let color = if checked { TEXT_STRONG } else { TEXT };
    let painter = ui.painter();
    painter.rect_filled(rect, 2.0, fill);
    let center = rect.center();
    let triangle = |x: f32| {
        let points = [(-4.0, -5.0), (5.0, 0.0), (-4.0, 5.0)]
            .map(|(dx, dy)| center + vec2(x + dx, dy))
            .to_vec();
        Shape::convex_polygon(points, color, Stroke::NONE)
    };
    let bar = |x: f32| {
        let bar = Rect::from_center_size(center + vec2(x, 0.0), vec2(2.5, 10.0));
        Shape::rect_filled(bar, 0.0, color)
    };
    match icon {
        PlayIcon::Play => {
            painter.add(triangle(0.0));
        }
        PlayIcon::Pause => {
            painter.add(bar(-2.5));
            painter.add(bar(2.5));
        }
        PlayIcon::Step => {
            painter.add(triangle(-2.0));
            painter.add(bar(5.0));
        }
    }
    response
}

/// Adds a small icon for a log level. The response reacts to clicks.
pub fn log_level_icon(ui: &mut Ui, level: Level) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ICON_SIZE, ICON_SIZE), Sense::click());
    let painter = ui.painter();
    let center = rect.center();
    let radius = ICON_SIZE / 2.0 - 1.0;
    let (color, symbol) = match level {
        Level::Error => {
            painter.circle_filled(center, radius, ERROR);
            (APP_BACKGROUND, "!")
        }
        Level::Warn => {
            let points = vec![
                pos2(center.x, rect.top() + 1.0),
                pos2(rect.right() - 0.5, rect.bottom() - 1.0),
                pos2(rect.left() + 0.5, rect.bottom() - 1.0),
            ];
            painter.add(Shape::convex_polygon(points, WARNING, Stroke::NONE));
            (APP_BACKGROUND, "!")
        }
        Level::Info | Level::Debug | Level::Trace => {
            painter.circle_filled(center, radius, TEXT);
            (WINDOW, "i")
        }
    };
    let offset = if level == Level::Warn { 1.5 } else { 0.0 };
    paint_symbol(ui, center + vec2(0.0, offset), symbol, color);
    response
}

fn paint_symbol(ui: &Ui, center: Pos2, symbol: &str, color: Color32) {
    ui.painter().text(
        center,
        egui::Align2::CENTER_CENTER,
        symbol,
        FontId::proportional(10.0),
        color,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_without_useless_digits() {
        assert_eq!(short_number(f64::from(0.3_f32)), "0.3");
        assert_eq!(short_number(-0.000_000_1), "0");
        assert_eq!(short_number(-10.0), "-10");
    }
}
