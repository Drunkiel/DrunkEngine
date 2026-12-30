//! Divides images into sprites, and changes their pivots and borders.

use std::path::PathBuf;

use egui::{
    Align2, Color32, CursorIcon, FontId, Key, Painter, Panel, PointerButton, Pos2, Rect, Response,
    ScrollArea, Sense, Shape, Stroke, StrokeKind, TextEdit, TextureHandle, Ui, Vec2, pos2, vec2,
};
use engine_editor::{
    EditorContext, EditorWindow,
    engine_assets::{
        Border, SpriteData, SpriteMode, SpriteRect, TextureAsset, TextureSettings,
        slicing::{self, Grid},
    },
    theme::{self, icons},
};

use crate::{
    reflect_ui,
    texture_ui::{SPRITE_MODES, border_rows, choice, pivot_rows},
    thumbnails::{self, paint_checkerboard},
};

const BORDER_COLOR: Color32 = Color32::from_rgb(0x5a, 0xd0, 0x5a);
const PIVOT_COLOR: Color32 = Color32::from_rgb(0x4a, 0xb4, 0xff);
/// How close the pointer has to be to grab something, in points.
const GRAB_DISTANCE: f32 = 6.0;
const MAX_ZOOM: f32 = 64.0;

/// Edits the image that is selected in the Project window. Changes have an effect only
/// once the user applies them.
#[derive(Default)]
pub struct SpriteEditor {
    path: PathBuf,
    /// The version of the image that the settings were read from.
    version: u64,
    saved: TextureSettings,
    settings: TextureSettings,
    selected: Option<usize>,
    /// The whole image, in the size that the GPU supports.
    image: Option<TextureHandle>,
    view: View,
    drag: Option<Drag>,
    slicing: SlicingOptions,
}

/// Which part of the image is shown.
#[derive(Clone, Copy, Default)]
struct View {
    /// The point of the image in the middle, in pixels.
    center: Vec2,
    /// Points on the screen per pixel. 0 until the image fits into the window.
    zoom: f32,
    rect: Option<Rect>,
}

impl View {
    fn to_screen(self, pixel: Vec2) -> Pos2 {
        let rect = self.rect.unwrap_or(Rect::ZERO);
        rect.center() + (pixel - self.center) * self.zoom
    }

    fn to_pixel(self, point: Pos2) -> Vec2 {
        let rect = self.rect.unwrap_or(Rect::ZERO);
        self.center + (point - rect.center()) / self.zoom
    }

    fn screen_rect(self, rect: SpriteRect) -> Rect {
        Rect::from_min_max(
            self.to_screen(vec2(rect.x as f32, rect.y as f32)),
            self.to_screen(vec2(rect.right() as f32, rect.bottom() as f32)),
        )
    }
}

/// What the user is changing with the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Handle {
    Pivot,
    /// Left, right, top or bottom.
    Border(usize),
    /// An edge or a corner: -1, 0 or 1 along each axis, with Y down.
    Edge(i8, i8),
    Inside,
}

#[derive(Clone, Copy, Debug)]
enum Drag {
    Change {
        handle: Handle,
        start: SpriteRect,
        /// Where the user pressed the button, in pixels.
        grabbed: Vec2,
    },
    /// A new sprite between this pixel and the pointer.
    New(Vec2),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum SlicingMode {
    #[default]
    Automatic,
    CellSize,
    CellCount,
}

struct SlicingOptions {
    mode: SlicingMode,
    cell: [u32; 2],
    counts: [u32; 2],
    offset: [u32; 2],
    padding: [u32; 2],
    keep_empty: bool,
    pivot: [f32; 2],
}

impl Default for SlicingOptions {
    fn default() -> Self {
        Self {
            mode: SlicingMode::default(),
            cell: [32, 32],
            counts: [4, 4],
            offset: [0, 0],
            padding: [0, 0],
            keep_empty: false,
            pivot: [0.5, 0.5],
        }
    }
}

impl EditorWindow for SpriteEditor {
    fn toolbar(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let texture = ctx.scene().assets().texture_at(&self.path).cloned();
        let Some(texture) = texture else {
            return;
        };
        theme::icon_form(ui, icons::CROP, "Slice", |ui| self.slice_menu(ui, &texture));
        theme::tool_separator(ui);
        let is_changed = self.settings != self.saved;
        ui.add_enabled_ui(is_changed, |ui| {
            if theme::icon_button(ui, icons::RESET, "Revert").clicked() {
                self.settings = self.saved.clone();
                self.selected = None;
            }
            if theme::icon_button(ui, icons::SAVE, "Apply").clicked() {
                self.apply(ctx);
            }
        });
        theme::tool_separator(ui);
        ui.weak(&texture.name);
    }

    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        self.follow_selection(ui, ctx);
        let texture = ctx.scene().assets().texture_at(&self.path).cloned();
        let Some(texture) = texture else {
            let text = "Select an image in the Project window.";
            theme::empty_state(ui, icons::IMAGE, text);
            return;
        };
        Panel::right("sprite_properties")
            .default_size(230.0)
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.properties(ui, &texture));
            });
        let rect = ui.available_rect_before_wrap();
        if !rect.is_positive() {
            return;
        }
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        self.navigate(ui, &response, texture.size);
        self.use_pointer(ui, &response, &texture);
        if ctx.is_focused() && !ui.ctx().text_edit_focused() {
            let is_deleted = ui.input(|i| i.key_pressed(Key::Delete));
            if is_deleted {
                self.delete_selected();
            }
        }
        self.paint(&ui.painter_at(rect), &texture);
    }
}

impl SpriteEditor {
    /// Shows another image once it is selected, but never throws away changes.
    fn follow_selection(&mut self, ui: &Ui, ctx: &EditorContext<'_>) {
        let assets = ctx.scene().assets();
        let has_changes = self.settings != self.saved;
        if let Some(path) = ctx.scene().selected_asset()
            && path != self.path
            && assets.texture_at(path).is_some()
            && !has_changes
        {
            self.path = path.to_owned();
            self.version = 0;
            self.view = View::default();
            self.selected = None;
        }
        let Some(texture) = assets.texture_at(&self.path) else {
            return;
        };
        if self.version != texture.version {
            self.version = texture.version;
            self.saved = texture.settings.clone();
            if !has_changes {
                self.settings = self.saved.clone();
            }
            let max_side = ui.input(|input| input.max_texture_side) as u32;
            self.image = Some(thumbnails::load(ui.ctx(), texture, max_side));
        }
    }

    fn apply(&mut self, ctx: &mut EditorContext<'_>) {
        let settings = self.settings.clone();
        match ctx.scene_mut().set_texture_settings(&self.path, settings) {
            Ok(()) => self.saved = self.settings.clone(),
            Err(error) => log::error!("{error}"),
        }
    }

    fn is_multiple(&self) -> bool {
        self.settings.sprite_mode == SpriteMode::Multiple
    }

    fn slice_menu(&mut self, ui: &mut Ui, texture: &TextureAsset) {
        ui.set_width(340.0);
        let options = &mut self.slicing;
        // Not a combo box, because opening one would close this menu.
        ui.horizontal(|ui| {
            for (mode, name) in [
                (SlicingMode::Automatic, "Automatic"),
                (SlicingMode::CellSize, "Cell Size"),
                (SlicingMode::CellCount, "Cell Count"),
            ] {
                ui.selectable_value(&mut options.mode, mode, name);
            }
        });
        ui.separator();
        let mut pair = |label: &str, values: &mut [u32; 2], min: f32| {
            let mut numbers = values.map(|value| value as f32);
            if reflect_ui::vector(ui, label, &mut numbers, 0.2) {
                *values = numbers.map(|number| number.round().max(min) as u32);
            }
        };
        match options.mode {
            SlicingMode::Automatic => {}
            SlicingMode::CellSize => pair("Pixels", &mut options.cell, 1.0),
            SlicingMode::CellCount => pair("Columns, Rows", &mut options.counts, 1.0),
        }
        if options.mode == SlicingMode::Automatic {
            ui.label("Finds parts that transparent pixels separate from each other.");
        } else {
            pair("Offset", &mut options.offset, 0.0);
            pair("Padding", &mut options.padding, 0.0);
            reflect_ui::bool_row(ui, "Keep Empty Cells", &mut options.keep_empty, false);
        }
        ui.add_space(4.0);
        let pivots = [
            ([0.5, 0.5], "Center"),
            ([0.5, 0.0], "Bottom"),
            ([0.0, 0.0], "Bottom Left"),
        ];
        theme::property(ui, "Pivot", |ui| {
            for (pivot, name) in pivots {
                ui.selectable_value(&mut options.pivot, pivot, name);
            }
        });
        ui.add_space(4.0);
        if ui.button("Slice").clicked() {
            self.slice(texture);
            ui.close();
        }
        ui.weak("Sprites at the same place keep their name, pivot and border.");
    }

    fn slice(&mut self, texture: &TextureAsset) {
        // Sprites count pixels of the original image, which may not fit on the GPU.
        let pixels = match texture.load(u32::MAX) {
            Ok(pixels) => pixels,
            Err(error) => {
                log::error!("could not load the image {}: {error}", texture.name);
                return;
            }
        };
        let options = &self.slicing;
        let (offset, padding) = (options.offset, options.padding);
        let grid = match options.mode {
            SlicingMode::Automatic => None,
            SlicingMode::CellSize => Some(Grid {
                cell: options.cell,
                offset,
                padding,
            }),
            SlicingMode::CellCount => Some(Grid::with_counts(
                texture.size,
                options.counts,
                offset,
                padding,
            )),
        };
        let rects = match grid {
            None => slicing::automatic(&pixels, 2),
            Some(grid) if options.keep_empty => grid.cells(texture.size),
            Some(grid) => slicing::without_empty(grid.cells(texture.size), &pixels),
        };
        self.settings.sprites =
            slicing::sprites(&self.settings, &texture.name, &rects, options.pivot);
        self.settings.sprite_mode = SpriteMode::Multiple;
        self.selected = None;
        log::info!("{} has {} sprites now", texture.name, rects.len());
    }

    fn delete_selected(&mut self) {
        if self.is_multiple()
            && let Some(index) = self.selected.take()
            && index < self.settings.sprites.len()
        {
            self.settings.sprites.remove(index);
        }
    }

    fn properties(&mut self, ui: &mut Ui, texture: &TextureAsset) {
        ui.add_space(4.0);
        choice(
            ui,
            "Sprite Mode",
            &mut self.settings.sprite_mode,
            &SPRITE_MODES,
        );
        ui.separator();
        if !self.is_multiple() {
            pivot_rows(ui, &mut self.settings.pivot);
            border_rows(ui, &mut self.settings.border);
            limit_border(&mut self.settings.border, texture.size);
            return;
        }
        let count = self.settings.sprites.len();
        let Some(index) = self.selected.filter(|index| *index < count) else {
            ui.label(format!("{count} sprites"));
            ui.add_space(4.0);
            ui.weak(
                "Drag over the image to add a sprite, or use Slice. Click a sprite to \
                 change it.\n\nThe wheel zooms, the right or middle button moves the image.",
            );
            return;
        };
        let sprite = &mut self.settings.sprites[index];
        let mut name = sprite.name.clone();
        theme::property(ui, "Name", |ui| {
            ui.add(TextEdit::singleline(&mut name).desired_width(f32::INFINITY));
        });
        sprite.name = name;
        let rect = &mut sprite.rect;
        let mut corner = [rect.x as f32, rect.y as f32];
        let mut size = [rect.width as f32, rect.height as f32];
        let changed = reflect_ui::vector(ui, "Position", &mut corner, 0.2);
        let names = ["W", "H"];
        let resized = reflect_ui::numbers_row(ui, "Size", names, 10.0, &mut size, 0.2, [false; 2]);
        if changed || resized.contains(&true) {
            let [x, y] = corner.map(|v| v.max(0.0).round() as u32);
            let [width, height] = size.map(|v| v.max(1.0).round() as u32);
            *rect = SpriteRect::new(x, y, width, height).clamped(texture.size);
        }
        pivot_rows(ui, &mut sprite.pivot);
        border_rows(ui, &mut sprite.border);
        limit_border(&mut sprite.border, [sprite.rect.width, sprite.rect.height]);
        ui.add_space(4.0);
        if ui.button("Delete Sprite").clicked() {
            self.delete_selected();
        }
    }

    fn navigate(&mut self, ui: &Ui, response: &Response, size: [u32; 2]) {
        let rect = response.rect;
        let size = vec2(size[0] as f32, size[1] as f32);
        self.view.rect = Some(rect);
        if self.view.zoom == 0.0 {
            self.view.center = size / 2.0;
            self.view.zoom = ((rect.size() - vec2(40.0, 40.0)) / size)
                .min_elem()
                .clamp(0.01, MAX_ZOOM);
        }
        let (delta, scroll, pointer) = ui.input(|input| {
            let pointer = &input.pointer;
            (
                pointer.delta(),
                input.smooth_scroll_delta.y,
                pointer.hover_pos(),
            )
        });
        let is_moving = response.dragged_by(PointerButton::Secondary)
            || response.dragged_by(PointerButton::Middle);
        if is_moving {
            self.view.center -= delta / self.view.zoom;
        }
        if response.hovered()
            && scroll != 0.0
            && let Some(pointer) = pointer
        {
            // The pixel under the pointer stays there.
            let pixel = self.view.to_pixel(pointer);
            let zoom = self.view.zoom * (scroll * 0.004).exp();
            self.view.zoom = zoom.clamp(0.01, MAX_ZOOM);
            self.view.center += pixel - self.view.to_pixel(pointer);
        }
    }

    /// The sprite that can be changed: its rectangle, pivot and border.
    fn current(&self, size: [u32; 2]) -> Option<(SpriteRect, [f32; 2], Border)> {
        if self.is_multiple() {
            let sprite = self.settings.sprites.get(self.selected?)?;
            Some((sprite.rect, sprite.pivot, sprite.border))
        } else {
            let whole = SpriteRect::new(0, 0, size[0], size[1]);
            Some((whole, self.settings.pivot, self.settings.border))
        }
    }

    fn use_pointer(&mut self, ui: &Ui, response: &Response, texture: &TextureAsset) {
        let (position, pressed, down) = ui.input(|input| {
            let pointer = &input.pointer;
            (
                pointer.latest_pos(),
                pointer.primary_pressed(),
                pointer.primary_down(),
            )
        });
        let Some(position) = position else {
            return;
        };
        let hovered = response
            .contains_pointer()
            .then(|| self.handle_at(position, texture.size))
            .flatten();
        let shown = match self.drag {
            Some(Drag::Change { handle, .. }) => Some(handle),
            _ => hovered,
        };
        if let Some(cursor) = shown.map(cursor) {
            ui.ctx().set_cursor_icon(cursor);
        }
        let pixel = self.view.to_pixel(position);
        if pressed && response.contains_pointer() {
            self.press(hovered, position, pixel, texture.size);
        }
        match self.drag {
            Some(Drag::Change {
                handle,
                start,
                grabbed,
            }) if down => self.change(handle, start, pixel - grabbed, pixel, texture.size),
            Some(Drag::New(start)) if !down => {
                self.drag = None;
                self.add_sprite(start, pixel, texture);
            }
            _ if !down => self.drag = None,
            _ => {}
        }
    }

    fn press(&mut self, hovered: Option<Handle>, position: Pos2, pixel: Vec2, size: [u32; 2]) {
        let mut handle = hovered;
        if handle.is_none() && self.is_multiple() {
            // The smallest one, so that sprites within others can be reached.
            let sprites = self.settings.sprites.iter().enumerate();
            self.selected = sprites
                .filter(|(_, sprite)| self.view.screen_rect(sprite.rect).contains(position))
                .min_by_key(|(_, sprite)| sprite.rect.area())
                .map(|(index, _)| index);
            if self.selected.is_none() {
                self.drag = Some(Drag::New(pixel));
                return;
            }
            handle = Some(Handle::Inside);
        }
        if let Some(handle) = handle
            && let Some((start, ..)) = self.current(size)
        {
            self.drag = Some(Drag::Change {
                handle,
                start,
                grabbed: pixel,
            });
        }
    }

    fn handle_at(&self, pointer: Pos2, size: [u32; 2]) -> Option<Handle> {
        let (rect, pivot, border) = self.current(size)?;
        let area = self.view.screen_rect(rect);
        if pivot_place(area, pivot).distance(pointer) <= GRAB_DISTANCE {
            return Some(Handle::Pivot);
        }
        let markers = border_markers(self.view, rect, border);
        let marker = markers
            .iter()
            .position(|marker| marker.distance(pointer) <= GRAB_DISTANCE);
        if let Some(side) = marker {
            return Some(Handle::Border(side));
        }
        if !self.is_multiple() || !area.expand(GRAB_DISTANCE).contains(pointer) {
            return None;
        }
        let side = |value: f32, low: f32, high: f32| {
            if (value - low).abs() <= GRAB_DISTANCE {
                -1
            } else if (value - high).abs() <= GRAB_DISTANCE {
                1
            } else {
                0
            }
        };
        match (
            side(pointer.x, area.left(), area.right()),
            side(pointer.y, area.top(), area.bottom()),
        ) {
            (0, 0) => Some(Handle::Inside),
            (x, y) => Some(Handle::Edge(x, y)),
        }
    }

    fn change(
        &mut self,
        handle: Handle,
        start: SpriteRect,
        offset: Vec2,
        pixel: Vec2,
        image: [u32; 2],
    ) {
        let settings = &mut self.settings;
        let (rect, pivot, border) = match settings.sprite_mode {
            SpriteMode::Single => (None, &mut settings.pivot, &mut settings.border),
            SpriteMode::Multiple => {
                let index = self.selected.unwrap_or(usize::MAX);
                let Some(sprite) = settings.sprites.get_mut(index) else {
                    return;
                };
                (
                    Some(&mut sprite.rect),
                    &mut sprite.pivot,
                    &mut sprite.border,
                )
            }
        };
        let inside = [
            (pixel.x - start.x as f32) / start.width as f32,
            1.0 - (pixel.y - start.y as f32) / start.height as f32,
        ];
        match (handle, rect) {
            (Handle::Pivot, _) => {
                // Attracted by corners, edges and the center.
                *pivot = inside.map(|place| {
                    let place = place.clamp(0.0, 1.0);
                    let near = [0.0, 0.5, 1.0]
                        .into_iter()
                        .find(|p| (place - p).abs() < 0.03);
                    near.unwrap_or((place * 1000.0).round() / 1000.0)
                });
            }
            (Handle::Border(side), _) => {
                let size = [start.width as f32, start.height as f32];
                let (value, length) = match side {
                    0 => (inside[0] * size[0], start.width),
                    1 => ((1.0 - inside[0]) * size[0], start.width),
                    2 => ((1.0 - inside[1]) * size[1], start.height),
                    _ => (inside[1] * size[1], start.height),
                };
                let sides = [
                    &mut border.left,
                    &mut border.right,
                    &mut border.top,
                    &mut border.bottom,
                ];
                // Up to the border on the other side.
                let other = *sides[side ^ 1];
                let limit = length.saturating_sub(other);
                *sides.into_iter().nth(side).unwrap_or(&mut 0) =
                    (value.round().max(0.0) as u32).min(limit);
            }
            (Handle::Edge(x, y), Some(rect)) => {
                let [low_x, high_x] = resized([start.x, start.right()], x, offset.x, image[0]);
                let [low_y, high_y] = resized([start.y, start.bottom()], y, offset.y, image[1]);
                *rect = SpriteRect::new(low_x, low_y, high_x - low_x, high_y - low_y);
                limit_border(border, [rect.width, rect.height]);
            }
            (Handle::Inside, Some(rect)) => {
                let moved = |start: u32, offset: f32, side: u32, limit: u32| {
                    let max = limit.saturating_sub(side) as f32;
                    (start as f32 + offset).round().clamp(0.0, max) as u32
                };
                rect.x = moved(start.x, offset.x, start.width, image[0]);
                rect.y = moved(start.y, offset.y, start.height, image[1]);
            }
            _ => {}
        }
    }

    fn add_sprite(&mut self, start: Vec2, end: Vec2, texture: &TextureAsset) {
        let Some(rect) = new_rect(start, end, texture.size) else {
            return;
        };
        let sprites = &self.settings.sprites;
        let sprite = SpriteData {
            id: self.settings.unused_sprite_id(),
            name: slicing::unused_name(sprites, &texture.name, sprites.len()),
            rect,
            pivot: [0.5, 0.5],
            border: Border::default(),
        };
        self.settings.sprites.push(sprite);
        self.selected = Some(self.settings.sprites.len() - 1);
    }

    fn paint(&self, painter: &Painter, texture: &TextureAsset) {
        let view = self.view;
        painter.rect_filled(painter.clip_rect(), 0.0, theme::APP_BACKGROUND);
        let whole = SpriteRect::new(0, 0, texture.size[0], texture.size[1]);
        let area = view.screen_rect(whole);
        paint_checkerboard(painter, area);
        if let Some(image) = &self.image {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(image.id(), area, uv, Color32::WHITE);
        }
        if self.is_multiple() {
            let stroke = Stroke::new(1.0, Color32::from_white_alpha(150));
            for sprite in &self.settings.sprites {
                let rect = view.screen_rect(sprite.rect);
                if rect.intersects(painter.clip_rect()) {
                    painter.rect_stroke(rect, 0.0, stroke, StrokeKind::Middle);
                }
            }
        }
        if let Some(Drag::New(start)) = self.drag
            && let Some(position) = painter.ctx().input(|input| input.pointer.latest_pos())
            && let Some(rect) = new_rect(start, view.to_pixel(position), texture.size)
        {
            let rect = view.screen_rect(rect);
            let stroke = Stroke::new(1.5, theme::SELECTION_OUTLINE);
            painter.rect_stroke(rect, 0.0, stroke, StrokeKind::Middle);
        }
        if let Some((rect, pivot, border)) = self.current(texture.size) {
            let name = self
                .selected
                .filter(|_| self.is_multiple())
                .and_then(|index| self.settings.sprites.get(index))
                .map(|sprite| sprite.name.as_str());
            paint_selected(painter, view, rect, pivot, border, name);
        }
    }
}

fn paint_selected(
    painter: &Painter,
    view: View,
    rect: SpriteRect,
    pivot: [f32; 2],
    border: Border,
    name: Option<&str>,
) {
    let area = view.screen_rect(rect);
    let stroke = Stroke::new(1.5, theme::SELECTION_OUTLINE);
    painter.rect_stroke(area, 0.0, stroke, StrokeKind::Middle);
    if let Some(name) = name {
        painter.text(
            area.left_top() - vec2(0.0, 3.0),
            Align2::LEFT_BOTTOM,
            name,
            FontId::proportional(11.0),
            theme::TEXT_STRONG,
        );
    }
    let markers = border_markers(view, rect, border);
    let line = Stroke::new(1.0, BORDER_COLOR);
    let widths = [border.left, border.right, border.top, border.bottom];
    for (side, (marker, width)) in markers.iter().zip(widths).enumerate() {
        match side {
            _ if width == 0 => {}
            0 | 1 => {
                painter.vline(marker.x, area.y_range(), line);
            }
            _ => {
                painter.hline(area.x_range(), marker.y, line);
            }
        }
    }
    for marker in markers {
        let square = Rect::from_center_size(marker, vec2(6.0, 6.0));
        painter.rect_filled(square, 0.0, BORDER_COLOR);
    }
    let center = pivot_place(area, pivot);
    painter.add(Shape::circle_stroke(
        center,
        5.0,
        Stroke::new(2.0, PIVOT_COLOR),
    ));
    painter.circle_filled(center, 1.5, PIVOT_COLOR);
}

fn pivot_place(area: Rect, pivot: [f32; 2]) -> Pos2 {
    pos2(
        area.left() + area.width() * pivot[0],
        area.bottom() - area.height() * pivot[1],
    )
}

/// The middles of the lines that show the border: left, right, top, bottom.
fn border_markers(view: View, rect: SpriteRect, border: Border) -> [Pos2; 4] {
    let area = view.screen_rect(rect);
    let center = area.center();
    [
        pos2(area.left() + border.left as f32 * view.zoom, center.y),
        pos2(area.right() - border.right as f32 * view.zoom, center.y),
        pos2(center.x, area.top() + border.top as f32 * view.zoom),
        pos2(center.x, area.bottom() - border.bottom as f32 * view.zoom),
    ]
}

fn cursor(handle: Handle) -> CursorIcon {
    match handle {
        Handle::Pivot => CursorIcon::Grab,
        Handle::Border(0 | 1) | Handle::Edge(_, 0) => CursorIcon::ResizeHorizontal,
        Handle::Border(_) | Handle::Edge(0, _) => CursorIcon::ResizeVertical,
        Handle::Edge(x, y) if x == y => CursorIcon::ResizeNwSe,
        Handle::Edge(..) => CursorIcon::ResizeNeSw,
        Handle::Inside => CursorIcon::Move,
    }
}

/// Moves one end of a range, which stays at least one pixel long.
fn resized([low, high]: [u32; 2], side: i8, offset: f32, limit: u32) -> [u32; 2] {
    let moved = |start: u32| (start as f32 + offset).round().max(0.0) as u32;
    match side {
        -1 => [moved(low).min(high - 1), high],
        1 => [low, moved(high).clamp(low + 1, limit.max(low + 1))],
        _ => [low, high],
    }
}

/// The whole pixels between two points. `None` for clicks and outside of the image.
fn new_rect(a: Vec2, b: Vec2, image: [u32; 2]) -> Option<SpriteRect> {
    let limit = |v: f32, max: u32| v.clamp(0.0, max as f32) as u32;
    let (min, max) = (a.min(b).floor(), a.max(b).ceil());
    let (x, y) = (limit(min.x, image[0]), limit(min.y, image[1]));
    let (right, bottom) = (limit(max.x, image[0]), limit(max.y, image[1]));
    let rect = SpriteRect::new(x, y, right.saturating_sub(x), bottom.saturating_sub(y));
    (rect.width >= 2 && rect.height >= 2).then_some(rect)
}

/// Keeps opposite borders from overlapping.
fn limit_border(border: &mut Border, [width, height]: [u32; 2]) {
    border.left = border.left.min(width);
    border.right = border.right.min(width - border.left);
    border.top = border.top.min(height);
    border.bottom = border.bottom.min(height - border.top);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_stay_inside_of_the_image() {
        assert_eq!(resized([10, 20], 1, 100.0, 32), [10, 32]);
        assert_eq!(resized([10, 20], -1, 100.0, 32), [19, 20]);
        assert_eq!(resized([10, 20], -1, -100.0, 32), [0, 20]);
        let rect = new_rect(vec2(20.5, 3.2), vec2(5.1, -8.0), [16, 16]);
        assert_eq!(rect, Some(SpriteRect::new(5, 0, 11, 4)));
        assert_eq!(new_rect(vec2(3.0, 3.0), vec2(3.5, 3.5), [16, 16]), None);
        let mut border = Border::all(10);
        limit_border(&mut border, [15, 30]);
        assert_eq!((border.left, border.right, border.top), (10, 5, 10));
    }

    #[test]
    fn handles_change_the_selected_sprite() {
        let mut editor = SpriteEditor {
            view: View {
                center: vec2(16.0, 16.0),
                zoom: 10.0,
                rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320.0, 320.0))),
            },
            ..Default::default()
        };
        editor.settings.sprite_mode = SpriteMode::Multiple;
        let rect = SpriteRect::new(8, 8, 16, 16);
        editor.settings.sprites = slicing::sprites(&editor.settings, "A", &[rect], [0.5, 0.5]);
        editor.selected = Some(0);
        let image = [32, 32];
        for (x, y, expected) in [
            (160.0, 160.0, Some(Handle::Pivot)),
            (80.0, 160.0, Some(Handle::Border(0))),
            (80.0, 80.0, Some(Handle::Edge(-1, -1))),
            (240.0, 120.0, Some(Handle::Edge(1, 0))),
            (120.0, 120.0, Some(Handle::Inside)),
            (20.0, 20.0, None),
        ] {
            assert_eq!(editor.handle_at(pos2(x, y), image), expected);
        }
        let sprite = |editor: &SpriteEditor| editor.settings.sprites[0].clone();
        editor.change(Handle::Border(3), rect, Vec2::ZERO, vec2(16.0, 20.0), image);
        assert_eq!(sprite(&editor).border.bottom, 4);
        editor.change(Handle::Pivot, rect, Vec2::ZERO, vec2(16.0, 23.8), image);
        assert_eq!(sprite(&editor).pivot, [0.5, 0.0]);
        editor.change(Handle::Inside, rect, vec2(50.0, -3.0), Vec2::ZERO, image);
        assert_eq!(sprite(&editor).rect, SpriteRect::new(16, 5, 16, 16));
    }
}
