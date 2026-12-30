//! The building blocks of all windows, so that they look the same everywhere.
//!
//! From large to small: a [`section`] with a header, a [`property`] in it, and fields such
//! as [`number_field`]. Lists consist of rows with a [`row_background`].

use std::{cell::Cell, rc::Rc};

use egui::{
    Align, Align2, Button, Color32, CornerRadius, CursorIcon, DragValue, Frame, Id, Key,
    KeyboardShortcut, Label, Layout, Margin, Painter, Popup, PopupCloseBehavior, Pos2, Rect,
    Response, RichText, Sense, Shape, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, pos2, vec2,
};
use log::Level;

use super::{
    CORNER, ROW_HEIGHT, SPACE, TEXT_SIZE, bold,
    icons::{self, Icon},
    palette::*,
};

const TOOLBAR_HEIGHT: f32 = 30.0;
/// Room for the icon or check mark of menu items.
const MENU_ITEM_PADDING: f32 = 28.0;
const LOG_ICON_SIZE: f32 = 15.0;
const CHECKBOX_SIZE: f32 = 15.0;

/// Text for names and headers, bolder than the rest.
pub fn title(text: impl Into<String>) -> RichText {
    RichText::new(text).font(bold(TEXT_SIZE)).color(TEXT_STRONG)
}

/// Adds an icon with the height of a row. The response reacts to clicks.
pub fn icon(ui: &mut Ui, icon: Icon, color: Color32) -> Response {
    let size = vec2(icons::SIZE, ui.spacing().interact_size.y);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    paint_icon(ui.painter(), rect.center(), icon, color);
    response
}

/// Paints an icon of the usual size.
pub fn paint_icon(painter: &Painter, center: Pos2, icon: Icon, color: Color32) {
    let rect = Rect::from_center_size(center, vec2(icons::SIZE, icons::SIZE));
    icon.paint(painter, rect, color);
}

/// A button that has only an icon.
pub fn icon_button(ui: &mut Ui, icon: Icon, tooltip: &str) -> Response {
    tool_button(ui, icon, false, tooltip)
}

/// Like [`icon_button`], for something that can be chosen or turned on.
pub fn tool_button(ui: &mut Ui, icon: Icon, selected: bool, tooltip: &str) -> Response {
    let height = ui.spacing().interact_size.y;
    let (rect, response) = ui.allocate_exact_size(vec2(height + 4.0, height), Sense::click());
    let fill = if selected {
        HIGHLIGHT
    } else if response.is_pointer_button_down_on() {
        BUTTON_PRESSED
    } else if response.hovered() || response.has_focus() {
        BUTTON
    } else {
        Color32::TRANSPARENT
    };
    let color = match (ui.is_enabled(), selected || response.hovered()) {
        (false, _) => TEXT_WEAK.gamma_multiply(0.6),
        (true, true) => TEXT_STRONG,
        (true, false) => TEXT,
    };
    ui.painter().rect_filled(rect, CORNER, fill);
    paint_icon(ui.painter(), rect.center(), icon, color);
    response.on_hover_text(tooltip)
}

/// A button with an icon that opens a menu, prepared with [`style_menu`].
pub fn icon_menu(ui: &mut Ui, icon: Icon, tooltip: &str, add_contents: impl FnOnce(&mut Ui)) {
    let button = icon_button(ui, icon, tooltip);
    Popup::menu(&button).show(|ui| {
        style_menu(ui);
        add_contents(ui);
    });
}

/// A button with an icon that opens a small form, such as the options of a command.
pub fn icon_form(ui: &mut Ui, icon: Icon, tooltip: &str, add_contents: impl FnOnce(&mut Ui)) {
    let button = icon_button(ui, icon, tooltip);
    Popup::from_toggle_button_response(&button)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(add_contents);
}

/// A button that shows what a field refers to. The text can be cut off.
pub fn reference_button(ui: &Ui, text: &str) -> Button<'static> {
    let color = if ui.is_enabled() { TEXT } else { TEXT_WEAK };
    Button::new(super::text_after_icon(text, color))
        .fill(INPUT)
        .truncate()
        // Moves the text to the left.
        .right_text("")
        .min_size(vec2(ui.available_width(), 0.0))
}

/// Paints the icon of a [`reference_button`].
pub fn reference_icon(ui: &Ui, button: &Response, icon: Icon, color: Color32) {
    let left = button.rect.left() + ui.spacing().button_padding.x - 2.0;
    let center = pos2(left + icons::SIZE / 2.0, button.rect.center().y);
    paint_icon(ui.painter(), center, icon, color);
}

/// A line between groups of controls in a toolbar.
pub fn tool_separator(ui: &mut Ui) {
    let size = vec2(SPACE * 2.0 + 1.0, ui.spacing().interact_size.y);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let range = rect.shrink2(vec2(0.0, 4.0)).y_range();
    let stroke = Stroke::new(1.0, OUTLINE);
    ui.painter().vline(rect.center().x, range, stroke);
}

/// Draws a toolbar across the top of `ui`. If `add_contents` adds nothing, the
/// toolbar takes no space.
pub(crate) fn toolbar(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    let mut rect = ui.available_rect_before_wrap();
    rect.set_height(TOOLBAR_HEIGHT);
    // Reserved now to be behind the contents, filled in if there are any.
    let background = ui.painter().add(Shape::Noop);

    let contents = rect.shrink2(vec2(SPACE + 2.0, 0.0));
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(contents)
            .layout(Layout::left_to_right(Align::Center)),
    );
    flat_buttons(&mut child);
    child.spacing_mut().item_spacing.x = 2.0;

    let start = child.cursor().min;
    add_contents(&mut child);
    if child.cursor().min == start {
        return;
    }

    let painter = ui.painter();
    painter.set(background, Shape::rect_filled(rect, 0.0, WINDOW));
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, BORDER),
    );
    ui.advance_cursor_after_rect(rect);
}

/// Buttons get a background only below the pointer.
pub(crate) fn flat_buttons(ui: &mut Ui) {
    let visuals = ui.visuals_mut();
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.fg_stroke.color = TEXT;
    visuals.widgets.hovered.weak_bg_fill = BUTTON;
    visuals.widgets.open.weak_bg_fill = BUTTON;
}

/// Adjusts a menu so that its items leave room for an icon or check mark.
pub fn style_menu(ui: &mut Ui) {
    ui.spacing_mut().button_padding = vec2(MENU_ITEM_PADDING, 4.0);
    ui.spacing_mut().item_spacing.y = 1.0;
    let widgets = &mut ui.visuals_mut().widgets;
    widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    widgets.inactive.fg_stroke.color = TEXT;
    widgets.hovered.weak_bg_fill = HIGHLIGHT;
    widgets.active.weak_bg_fill = HIGHLIGHT;
    widgets.open.weak_bg_fill = HIGHLIGHT;
}

/// An item of a menu prepared with [`style_menu`].
pub fn menu_item(ui: &mut Ui, title: &str, checked: bool) -> Response {
    let response = ui.button(title);
    if checked {
        paint_menu_icon(ui, &response, icons::CHECK, ACCENT);
    }
    response
}

/// Like [`menu_item`], with an icon.
pub fn menu_entry(ui: &mut Ui, icon: Icon, color: Color32, title: &str) -> Response {
    let response = ui.button(title);
    paint_menu_icon(ui, &response, icon, color);
    response
}

/// Like [`menu_entry`], for something that can be on or off.
pub fn menu_toggle(ui: &mut Ui, icon: Icon, title: &str, checked: bool) -> Response {
    let response = menu_entry(ui, icon, TEXT, title);
    if checked {
        let center = pos2(
            response.rect.right() - MENU_ITEM_PADDING / 2.0,
            response.rect.center().y,
        );
        paint_icon(ui.painter(), center, icons::CHECK, ACCENT);
    }
    response
}

/// An item that opens another menu, which is prepared with [`style_menu`].
pub fn submenu(
    ui: &mut Ui,
    icon: Icon,
    color: Color32,
    title: &str,
    add_contents: impl FnOnce(&mut Ui),
) {
    let button = ui.menu_button(title, |ui| {
        style_menu(ui);
        add_contents(ui);
    });
    paint_menu_icon(ui, &button.response, icon, color);
}

/// An item of a menu prepared with [`style_menu`] that does something. Closes the
/// menu and returns `true` when clicked.
pub(crate) fn menu_action(
    ui: &mut Ui,
    icon: Option<Icon>,
    title: &str,
    shortcut: Option<&KeyboardShortcut>,
    enabled: bool,
) -> bool {
    let mut button = Button::new(title);
    if let Some(shortcut) = shortcut {
        button = button.shortcut_text(ui.ctx().format_shortcut(shortcut));
    }
    let clicked = ui
        .add_enabled_ui(enabled, |ui| {
            let response = ui.add(button);
            if let Some(icon) = icon {
                paint_menu_icon(ui, &response, icon, TEXT);
            }
            response.clicked()
        })
        .inner;
    if clicked {
        ui.close();
    }
    clicked
}

fn paint_menu_icon(ui: &Ui, item: &Response, icon: Icon, color: Color32) {
    let color = if ui.is_enabled() {
        color
    } else {
        color.gamma_multiply(0.4)
    };
    let center = pos2(
        item.rect.left() + MENU_ITEM_PADDING / 2.0,
        item.rect.center().y,
    );
    paint_icon(ui.painter(), center, icon, color);
}

/// The background of a row in a list.
pub fn row_background(ui: &Ui, rect: Rect, selected: bool, hovered: bool) {
    let fill = if selected {
        HIGHLIGHT
    } else if hovered {
        ROW_ALTERNATE
    } else {
        return;
    };
    ui.painter().rect_filled(rect, CORNER, fill);
}

/// A row with an icon and a name, as wide as the list. Used where a list has nothing
/// special, for example to choose a page.
pub fn list_row(
    ui: &mut Ui,
    icon: Icon,
    color: Color32,
    name: &str,
    depth: usize,
    selected: bool,
) -> Response {
    let size = vec2(ui.available_width(), ROW_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    row_background(ui, rect, selected, response.hovered());
    let left = rect.left() + SPACE + depth as f32 * 14.0;
    let center = pos2(left + icons::SIZE / 2.0, rect.center().y);
    paint_icon(ui.painter(), center, icon, color);
    ui.painter_at(rect).text(
        pos2(left + icons::SIZE + 6.0, rect.center().y),
        Align2::LEFT_CENTER,
        name,
        egui::FontId::proportional(TEXT_SIZE),
        if selected { TEXT_STRONG } else { TEXT },
    );
    response
}

/// The triangle of something that can be folded. Returns whether it was clicked.
pub fn fold_arrow(ui: &Ui, rect: Rect, id: Id, is_open: bool) -> bool {
    let response = ui.interact(rect, id, Sense::click());
    paint_fold_arrow(ui, rect.center(), is_open, response.hovered());
    response.clicked()
}

fn paint_fold_arrow(ui: &Ui, center: Pos2, is_open: bool, hovered: bool) {
    let icon = if is_open {
        icons::CHEVRON_DOWN
    } else {
        icons::CHEVRON_RIGHT
    };
    let color = if hovered { TEXT_STRONG } else { TEXT_WEAK };
    let rect = Rect::from_center_size(center, vec2(11.0, 11.0));
    icon.paint(ui.painter(), rect, color);
}

/// The header of a part of a window that can be folded, for [`section`].
pub struct SectionHeader<'a> {
    pub icon: Icon,
    /// One of the colours in [`kind`].
    pub color: Color32,
    pub title: &'a str,
    pub title_color: Color32,
    /// A checkbox in front of the title: whether it is checked, and whether that differs
    /// between the selected objects.
    pub checked: Option<(&'a mut bool, bool)>,
}

impl<'a> SectionHeader<'a> {
    pub fn new(icon: Icon, color: Color32, title: &'a str) -> Self {
        Self {
            icon,
            color,
            title,
            title_color: TEXT_STRONG,
            checked: None,
        }
    }
}

/// What the user does with a header.
pub struct SectionResponse {
    /// Whether to show the contents, with [`section_body`].
    pub is_open: bool,
    /// The whole header, for example for a context menu.
    pub header: Response,
    /// Whether the checkbox was clicked.
    pub toggled: bool,
}

/// Adds the header of a section. `add_controls` can add buttons, from right to left.
pub fn section(
    ui: &mut Ui,
    id: Id,
    header: SectionHeader<'_>,
    add_controls: impl FnOnce(&mut Ui),
) -> SectionResponse {
    let size = vec2(ui.available_width(), ROW_HEIGHT + 4.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let mut is_open = ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(true);
    if response.clicked() {
        is_open = !is_open;
        ui.data_mut(|data| data.insert_temp(id, is_open));
    }
    let fill = if response.hovered() {
        SECTION_HOVERED
    } else {
        SECTION
    };
    ui.painter().rect_filled(rect, CORNER, fill);

    let inner = rect.shrink2(vec2(SPACE, 0.0));
    let layout = Layout::left_to_right(Align::Center);
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner).layout(layout));
    let (arrow, _) = child.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
    paint_fold_arrow(ui, arrow.center(), is_open, response.hovered());
    self::icon(&mut child, header.icon, header.color);
    let mut toggled = false;
    if let Some((checked, mixed)) = header.checked {
        toggled = checkbox(&mut child, checked, "", mixed).changed();
    }
    child.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.scope(|ui| {
            flat_buttons(ui);
            add_controls(ui);
        });
        ui.with_layout(layout, |ui| {
            let text = title(header.title).color(header.title_color);
            ui.add(Label::new(text).selectable(false).truncate());
        });
    });
    SectionResponse {
        is_open,
        header: response,
        toggled,
    }
}

/// The contents of a section.
pub fn section_body<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let margin = Margin {
        left: 10,
        right: 4,
        top: 2,
        bottom: 8,
    };
    Frame::new()
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add_contents(ui)
        })
        .inner
}

/// The name of what a window shows, with a large icon.
pub fn item_header(ui: &mut Ui, icon: Icon, color: Color32, name: &str) {
    ui.horizontal(|ui| {
        large_icon(ui, icon, color);
        ui.add(Label::new(title(name)).truncate());
    });
    ui.add_space(SPACE);
}

/// The icon in front of the name of what a window shows.
pub fn large_icon(ui: &mut Ui, icon: Icon, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
    icon.paint(ui.painter(), rect.shrink(1.0), color);
}

/// The name of a group of controls that cannot be folded.
pub fn group_title(ui: &mut Ui, text: &str) {
    ui.add_space(SPACE);
    ui.label(title(text));
}

/// A row with a label on the left and controls in the rest of the width.
pub fn property(ui: &mut Ui, label: &str, add_controls: impl FnOnce(&mut Ui)) {
    let label_width = (ui.available_width() * 0.38).clamp(84.0, 220.0);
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

/// A checkbox that is filled when it is checked. `mixed` stands for objects with
/// different values.
pub fn checkbox(ui: &mut Ui, checked: &mut bool, text: &str, mixed: bool) -> Response {
    let galley = (!text.is_empty()).then(|| {
        let font = egui::FontId::proportional(TEXT_SIZE);
        ui.painter().layout_no_wrap(text.to_owned(), font, TEXT)
    });
    let text_width = galley.as_ref().map_or(0.0, |galley| galley.size().x + 6.0);
    let size = vec2(
        CHECKBOX_SIZE + text_width,
        ui.spacing().interact_size.y.max(CHECKBOX_SIZE),
    );
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *checked = mixed || !*checked;
        response.mark_changed();
    }
    let opacity = if ui.is_enabled() { 1.0 } else { 0.5 };
    let center = pos2(rect.left() + CHECKBOX_SIZE / 2.0, rect.center().y);
    let square = Rect::from_center_size(center, vec2(CHECKBOX_SIZE, CHECKBOX_SIZE));
    let is_filled = *checked && !mixed;
    let fill = if is_filled { ACCENT } else { INPUT };
    let painter = ui.painter();
    painter.rect_filled(square, 3.0, fill.gamma_multiply(opacity));
    if !is_filled || response.hovered() || response.has_focus() {
        let color = if response.hovered() || response.has_focus() {
            TEXT_WEAK
        } else {
            OUTLINE
        };
        painter.rect_stroke(square, 3.0, Stroke::new(1.0, color), StrokeKind::Inside);
    }
    if mixed {
        icons::MINUS.paint(painter, square.shrink(2.0), TEXT);
    } else if *checked {
        icons::CHECK.paint(painter, square.shrink(1.5), APP_BACKGROUND);
    }
    if let Some(galley) = galley {
        let position = pos2(
            square.right() + 6.0,
            rect.center().y - galley.size().y / 2.0,
        );
        painter.galley(position, galley, TEXT.gamma_multiply(opacity));
    }
    response
}

/// A text field for searching, with a button that clears it.
pub fn search_field(ui: &mut Ui, text: &mut String, hint: &str) -> Response {
    let margin = Margin {
        left: 24,
        right: 20,
        top: 3,
        bottom: 3,
    };
    let edit = TextEdit::singleline(text)
        .hint_text(hint)
        .margin(margin)
        .desired_width(f32::INFINITY);
    let mut response = ui.add(edit);
    let rect = response.rect;
    let center = pos2(rect.left() + 13.0, rect.center().y);
    let lens = Rect::from_center_size(center, vec2(13.0, 13.0));
    icons::SEARCH.paint(ui.painter(), lens, TEXT_WEAK);
    if !text.is_empty() {
        let center = pos2(rect.right() - 11.0, rect.center().y);
        let cross = Rect::from_center_size(center, vec2(16.0, 16.0));
        let clear = ui
            .interact(cross, response.id.with("clear"), Sense::click())
            .on_hover_cursor(CursorIcon::Default);
        let color = if clear.hovered() {
            TEXT_STRONG
        } else {
            TEXT_WEAK
        };
        icons::CROSS.paint(ui.painter(), cross.shrink(2.0), color);
        let is_escape = response.has_focus() && ui.input(|i| i.key_pressed(Key::Escape));
        if clear.clicked() || is_escape {
            text.clear();
            response.mark_changed();
        }
    }
    response
}

/// Explains why a window has nothing to show.
pub fn empty_state(ui: &mut Ui, icon: Icon, text: &str) {
    const ICON: f32 = 36.0;
    let rect = ui.available_rect_before_wrap();
    let width = (rect.width() - SPACE * 4.0).clamp(40.0, 320.0);
    let font = egui::FontId::proportional(TEXT_SIZE);
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, TEXT_WEAK, width);
    job.halign = Align::Center;
    let galley = ui.painter().layout_job(job);
    let height = ICON + 10.0 + galley.size().y;
    let top = pos2(
        rect.center().x,
        (rect.center().y - height / 2.0).max(rect.top()),
    );
    let square = Rect::from_center_size(top + vec2(0.0, ICON / 2.0), vec2(ICON, ICON));
    icon.paint(ui.painter(), square, OUTLINE);
    ui.painter()
        .galley(top + vec2(0.0, ICON + 10.0), galley, TEXT_WEAK);
}

/// A box with a hint in a window.
pub fn note(ui: &mut Ui, icon: Icon, color: Color32, text: &str) {
    Frame::new()
        .fill(SECTION)
        .corner_radius(CORNER)
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_top(|ui| {
                self::icon(ui, icon, color);
                ui.add(Label::new(text).wrap());
            });
        });
}

/// One of the buttons that start and stop the game.
pub(crate) fn play_button(ui: &Ui, rect: Rect, icon: Icon, checked: bool) -> Response {
    let response = ui.interact(rect, ui.id().with(rect.left() as i32), Sense::click());
    let fill = if checked {
        BUTTON_PRESSED
    } else if response.hovered() {
        BUTTON
    } else {
        Color32::TRANSPARENT
    };
    let color = if checked { TEXT_STRONG } else { TEXT };
    ui.painter().rect_filled(rect, CORNER, fill);
    paint_icon(ui.painter(), rect.center(), icon, color);
    response
}

/// Paints the icon of a tab, and marks that of the focused window.
pub(crate) fn paint_tab(tab: &Response, icon: Icon, is_focused: bool) {
    // `interact_rect` excludes the part scrolled out of the tab bar.
    let painter = tab
        .ctx
        .layer_painter(tab.layer_id)
        .with_clip_rect(tab.interact_rect);
    let center = pos2(
        tab.rect.left() + super::TAB_PADDING + icons::SIZE / 2.0,
        tab.rect.center().y,
    );
    let color = if is_focused { ACCENT } else { TEXT_WEAK };
    paint_icon(&painter, center, icon, color);
    if is_focused {
        let line = Rect::from_min_size(tab.rect.min, vec2(tab.rect.width(), 2.0));
        let corners = CornerRadius {
            nw: 2,
            ne: 2,
            sw: 0,
            se: 0,
        };
        painter.rect_filled(line, corners, ACCENT);
    }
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
    child.spacing_mut().button_padding.x = 4.0;
    let widgets = &mut child.visuals_mut().widgets;
    for widget in [
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
    ] {
        widget.weak_bg_fill = INPUT;
        widget.bg_stroke = Stroke::NONE;
    }
    widgets.hovered.bg_stroke = Stroke::new(1.0, OUTLINE);
    widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    child.add_sized(size, field)
}

/// Writes a number without digits that only come from limited precision.
fn short_number(value: f64) -> String {
    // Adding zero turns -0 into 0.
    ((value * 1e5).round() / 1e5 + 0.0).to_string()
}

/// Adds a small icon for a log level. The response reacts to clicks.
pub fn log_level_icon(ui: &mut Ui, level: Level) -> Response {
    let size = vec2(LOG_ICON_SIZE, LOG_ICON_SIZE);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    paint_log_level(ui, rect.center(), level);
    response
}

/// Paints what [`log_level_icon`] adds.
pub fn paint_log_level(ui: &Ui, center: Pos2, level: Level) {
    let rect = Rect::from_center_size(center, vec2(LOG_ICON_SIZE, LOG_ICON_SIZE));
    let painter = ui.painter();
    let radius = LOG_ICON_SIZE / 2.0 - 1.0;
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
            painter.circle_filled(center, radius, TEXT_WEAK);
            (APP_BACKGROUND, "i")
        }
    };
    let offset = if level == Level::Warn { 1.5 } else { 0.0 };
    paint_symbol(ui, center + vec2(0.0, offset), symbol, color);
}

fn paint_symbol(ui: &Ui, center: Pos2, symbol: &str, color: Color32) {
    ui.painter().text(
        center,
        egui::Align2::CENTER_CENTER,
        symbol,
        bold(10.0),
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
