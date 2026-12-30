//! Sprites, and turning them, texts and user interfaces into triangles.

use std::{borrow::Cow, collections::HashMap, sync::Arc};

use bevy_ecs::{component::Component, entity::Entity, world::World};
use bevy_reflect::{Reflect, std_traits::ReflectDefault};
use bytemuck::{Pod, Zeroable};
use engine_assets::{SpriteView, TextureAsset};
use glam::{Mat4, Vec2, Vec3, Vec4, vec2, vec3};

use crate::{
    ObjectId, Scene,
    assets::{Assets, DEFAULT_SORTING_LAYER, SortingLayers, SpriteReference},
    components::{Color, WithAlpha},
    render::{Frustum, ViewPoint},
    ui::{
        self, Canvas, Element, FillDirection, GlyphImage, Image, ImageType, Layout, RectTransform,
        RenderMode, Text, TextCache, canvas_of,
    },
};

/// Attribute of text fields with the name of a sorting layer.
#[derive(Clone, Copy, Debug, Reflect)]
pub struct SortingLayerName;

/// More tiles than this would only cost time. The sprite is drawn larger instead.
const MAX_TILES: f32 = 4096.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub enum SpriteDrawMode {
    /// As large as the image, see "Pixels Per Unit" in its settings.
    #[default]
    Simple,
    /// The border of the sprite keeps its size.
    Sliced,
    /// Repeats the sprite.
    Tiled,
}

/// Draws a sprite at the position of the object, facing the Z axis.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct SpriteRenderer {
    pub sprite: SpriteReference,
    #[reflect(@WithAlpha)]
    pub color: Color,
    pub flip_x: bool,
    pub flip_y: bool,
    pub draw_mode: SpriteDrawMode,
    /// In units, for sprites that are sliced or tiled.
    pub size: Vec2,
    /// Layers further down in the project settings are in front.
    #[reflect(@SortingLayerName)]
    pub sorting_layer: String,
    /// Within a layer, higher ones are in front. If they are equal, closer ones are.
    pub order_in_layer: i32,
}

impl Default for SpriteRenderer {
    fn default() -> Self {
        Self {
            sprite: SpriteReference::default(),
            color: Color::WHITE,
            flip_x: false,
            flip_y: false,
            draw_mode: SpriteDrawMode::default(),
            size: Vec2::ONE,
            sorting_layer: DEFAULT_SORTING_LAYER.to_owned(),
            order_in_layer: 0,
        }
    }
}

impl SpriteRenderer {
    /// The corners relative to the object: the lowest and the highest one.
    pub fn bounds(&self, sprite: &SpriteView<'_>) -> [Vec2; 2] {
        let size = match self.draw_mode {
            SpriteDrawMode::Simple => Vec2::from(sprite.size()),
            SpriteDrawMode::Sliced | SpriteDrawMode::Tiled => self.size.max(Vec2::ZERO),
        };
        let min = -Vec2::from(sprite.pivot) * size;
        let max = min + size;
        let mirror = vec2(
            if self.flip_x { -1.0 } else { 1.0 },
            if self.flip_y { -1.0 } else { 1.0 },
        );
        let (a, b) = (min * mirror, max * mirror);
        [a.min(b), a.max(b)]
    }
}

/// The corners of sprites and of elements of user interfaces in the world. `screen` is the
/// size of the screen in pixels; canvases for it are shown with one unit per pixel.
pub fn outlines(scene: &Scene, objects: &[ObjectId], screen: Vec2) -> Vec<(ObjectId, [Vec3; 4])> {
    let assets = scene.world().resource::<Assets>();
    let mut layouts: HashMap<ObjectId, Layout> = HashMap::new();
    let mut result = Vec::new();
    for id in objects {
        if let Some(renderer) = scene.component::<SpriteRenderer>(*id)
            && let Some(sprite) = renderer.sprite.get(assets)
        {
            let corners = rect_corners(scene.world_matrix(*id), renderer.bounds(&sprite));
            result.push((*id, corners));
        }
        if scene.component::<RectTransform>(*id).is_none() {
            continue;
        }
        if let Some(canvas) = canvas_of(scene, *id)
            && let (Some(canvas_entity), Some(entity)) = (scene.entity(canvas), scene.entity(*id))
        {
            let layout = layouts.entry(canvas).or_insert_with(|| {
                ui::layout_canvas(scene, canvas_entity, scene.world_matrix(canvas), screen)
            });
            result.extend(layout.get(entity).map(|element| (*id, element.corners())));
        }
    }
    result
}

/// The corners of a rectangle in the plane of an object.
pub fn rect_corners(matrix: Mat4, [min, max]: [Vec2; 2]) -> [Vec3; 4] {
    [min, vec2(max.x, min.y), max, vec2(min.x, max.y)]
        .map(|corner| matrix.transform_point3(corner.extend(0.0)))
}

#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct SpriteVertex {
    /// In the world, or in clip space if the batch is an overlay.
    pub position: Vec3,
    pub uv: Vec2,
    /// sRGB with straight alpha.
    pub color: [u8; 4],
}

/// What the triangles of a batch show.
#[derive(Clone, Debug)]
pub enum SpriteTexture {
    Image(Arc<TextureAsset>),
    Glyphs(Arc<GlyphImage>),
}

/// Triangles that are drawn together.
#[derive(Clone, Debug)]
pub struct SpriteBatch {
    pub texture: SpriteTexture,
    /// In front of everything in the world.
    pub is_overlay: bool,
    pub first_index: u32,
    pub index_count: u32,
}

/// Sprites and user interfaces of a picture, in the order in which they are drawn.
#[derive(Clone, Debug, Default)]
pub struct SpriteGeometry {
    pub vertices: Vec<SpriteVertex>,
    pub indices: Vec<u32>,
    pub batches: Vec<SpriteBatch>,
    /// The number of sprites, images and texts.
    pub objects: u32,
}

/// How canvases for the screen are drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScreenCanvases {
    /// On the screen, with its size in pixels.
    Overlay(Vec2),
    /// As objects in the world where one pixel is one unit, to edit them. Contains the
    /// size of the screen in pixels.
    InWorld(Vec2),
}

impl ScreenCanvases {
    pub fn screen(self) -> Vec2 {
        match self {
            Self::Overlay(size) | Self::InWorld(size) => size,
        }
    }
}

/// Something that is sorted with others by layer, order and distance.
struct Item<'a> {
    rank: usize,
    order: i32,
    depth: f32,
    matrix: Mat4,
    content: Content<'a>,
}

enum Content<'a> {
    Sprite(&'a SpriteRenderer),
    Canvas(Entity),
}

/// Collects sprites and canvases while the objects of a scene are visited.
pub(crate) struct SpriteCollector<'a> {
    items: Vec<Item<'a>>,
    screen_canvases: Vec<(i32, Entity)>,
    assets: &'a Assets,
    layers: &'a SortingLayers,
    from: ViewPoint,
    frustum: Frustum,
}

impl<'a> SpriteCollector<'a> {
    pub fn new(world: &'a World, from: ViewPoint) -> Self {
        Self {
            items: Vec::new(),
            screen_canvases: Vec::new(),
            assets: world.resource::<Assets>(),
            layers: world.resource::<SortingLayers>(),
            from,
            frustum: Frustum::new(from.projection * from.view),
        }
    }

    pub fn add_sprite(&mut self, renderer: &'a SpriteRenderer, matrix: Mat4) {
        let Some(sprite) = renderer.sprite.get(self.assets) else {
            return;
        };
        let [a, _, b, _] = rect_corners(matrix, renderer.bounds(&sprite));
        let center = (a + b) / 2.0;
        // The other diagonal can be longer if the object is skewed.
        let radius = (b - a).length() / 2.0 * 1.5;
        if !self.frustum.contains_sphere(center, radius) {
            return;
        }
        self.items.push(Item {
            rank: self.layers.rank(&renderer.sorting_layer),
            order: renderer.order_in_layer,
            depth: self.from.view.transform_point3(matrix.w_axis.truncate()).z,
            matrix,
            content: Content::Sprite(renderer),
        });
    }

    pub fn add_canvas(&mut self, entity: Entity, canvas: &Canvas, matrix: Mat4) {
        match canvas.render_mode {
            RenderMode::ScreenSpace => {
                self.screen_canvases.push((canvas.order_in_layer, entity));
            }
            RenderMode::WorldSpace => self.items.push(Item {
                rank: self.layers.rank(&canvas.sorting_layer),
                order: canvas.order_in_layer,
                depth: self.from.view.transform_point3(matrix.w_axis.truncate()).z,
                matrix,
                content: Content::Canvas(entity),
            }),
        }
    }

    pub fn finish(mut self, scene: &Scene, canvases: ScreenCanvases) -> SpriteGeometry {
        if self.items.is_empty() && self.screen_canvases.is_empty() {
            return SpriteGeometry::default();
        }
        // Both sorts keep the order of the hierarchy for equal objects.
        self.items.sort_by(|a, b| {
            (a.rank, a.order)
                .cmp(&(b.rank, b.order))
                .then(b.depth.total_cmp(&a.depth))
        });
        self.screen_canvases.sort_by_key(|(order, _)| *order);

        let mut text = scene.world().resource::<TextCache>().lock();
        text.begin();
        loop {
            let mut painter = Painter::new(scene, self.assets, &mut text, self.from);
            for item in &self.items {
                match item.content {
                    Content::Sprite(renderer) => painter.sprite(renderer, item.matrix),
                    Content::Canvas(entity) => {
                        painter.canvas(entity, item.matrix, canvases.screen());
                    }
                }
            }
            if let ScreenCanvases::Overlay(screen) = canvases {
                painter.overlay = Some(screen.max(Vec2::ONE));
            }
            for (_, entity) in &self.screen_canvases {
                painter.canvas(*entity, Mat4::IDENTITY, canvases.screen());
            }
            let geometry = painter.finish();
            if !text.grow_if_full() {
                return geometry;
            }
        }
    }
}

/// Which texture a batch has. The image with letters is known only at the end.
#[derive(Clone)]
enum BatchTexture {
    Image(Arc<TextureAsset>),
    Glyphs,
}

struct Painter<'a> {
    scene: &'a Scene,
    assets: &'a Assets,
    text: &'a mut ui::TextSystem,
    from: ViewPoint,
    /// The size of the screen in pixels while drawing canvases on it.
    overlay: Option<Vec2>,
    vertices: Vec<SpriteVertex>,
    indices: Vec<u32>,
    batches: Vec<(BatchTexture, bool, u32)>,
    objects: u32,
}

/// Part of a sprite: its corners relative to the object, and those in the texture as
/// left, top, right and bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Piece {
    min: Vec2,
    max: Vec2,
    uv: [f32; 4],
}

impl Piece {
    /// The corners with their places in the texture, in the order of [`rect_corners`].
    fn corners(&self) -> [(Vec2, Vec2); 4] {
        let [left, top, right, bottom] = self.uv;
        [
            (self.min, vec2(left, bottom)),
            (vec2(self.max.x, self.min.y), vec2(right, bottom)),
            (self.max, vec2(right, top)),
            (vec2(self.min.x, self.max.y), vec2(left, top)),
        ]
    }
}

impl<'a> Painter<'a> {
    fn new(
        scene: &'a Scene,
        assets: &'a Assets,
        text: &'a mut ui::TextSystem,
        from: ViewPoint,
    ) -> Self {
        Self {
            scene,
            assets,
            text,
            from,
            overlay: None,
            vertices: Vec::new(),
            indices: Vec::new(),
            batches: Vec::new(),
            objects: 0,
        }
    }

    fn finish(self) -> SpriteGeometry {
        let uses_glyphs =
            |(texture, ..): &(BatchTexture, bool, u32)| matches!(texture, BatchTexture::Glyphs);
        let glyphs = self
            .batches
            .iter()
            .any(uses_glyphs)
            .then(|| self.text.image());
        let ends = self
            .batches
            .iter()
            .skip(1)
            .map(|(.., start)| *start)
            .chain([self.indices.len() as u32]);
        let batches = self.batches.iter().zip(ends);
        let batches = batches.filter_map(|((texture, is_overlay, start), end)| {
            Some(SpriteBatch {
                texture: match texture {
                    BatchTexture::Image(texture) => SpriteTexture::Image(texture.clone()),
                    BatchTexture::Glyphs => SpriteTexture::Glyphs(glyphs.clone()?),
                },
                is_overlay: *is_overlay,
                first_index: *start,
                index_count: end - start,
            })
        });
        SpriteGeometry {
            batches: batches.collect(),
            vertices: self.vertices,
            indices: self.indices,
            objects: self.objects,
        }
    }

    /// Continues the current batch if it has the same texture.
    fn begin(&mut self, texture: BatchTexture) {
        let is_overlay = self.overlay.is_some();
        if let Some((current, overlay, _)) = self.batches.last()
            && *overlay == is_overlay
        {
            let is_same = match (current, &texture) {
                (BatchTexture::Image(a), BatchTexture::Image(b)) => a.version == b.version,
                (BatchTexture::Glyphs, BatchTexture::Glyphs) => true,
                _ => false,
            };
            if is_same {
                return;
            }
        }
        let start = self.indices.len() as u32;
        self.batches.push((texture, is_overlay, start));
    }

    fn sprite(&mut self, renderer: &SpriteRenderer, matrix: Mat4) {
        let assets = self.assets;
        let Some(texture) = assets.texture(renderer.sprite.texture) else {
            return;
        };
        let Some(sprite) = texture.sprite(renderer.sprite.sprite) else {
            return;
        };
        self.objects += 1;
        self.begin(BatchTexture::Image(texture.clone()));
        let mirror = vec3(
            if renderer.flip_x { -1.0 } else { 1.0 },
            if renderer.flip_y { -1.0 } else { 1.0 },
            1.0,
        );
        let unmirrored = SpriteRenderer {
            flip_x: false,
            flip_y: false,
            sorting_layer: String::new(),
            ..renderer.clone()
        };
        let [min, max] = unmirrored.bounds(&sprite);
        let matrix = matrix * Mat4::from_scale(mirror);
        let unit = 1.0 / sprite.pixels_per_unit;
        let color = renderer.color.to_bytes();
        let pieces = match renderer.draw_mode {
            SpriteDrawMode::Simple => vec![whole(&sprite, min, max)],
            SpriteDrawMode::Sliced => sliced(&sprite, min, max, unit),
            SpriteDrawMode::Tiled => tiled(&sprite, min, max, unit),
        };
        for piece in pieces {
            self.piece(matrix, &piece, color, &[]);
        }
    }

    fn canvas(&mut self, canvas: Entity, matrix: Mat4, screen: Vec2) {
        let layout = ui::place_canvas(self.scene, self.text, canvas, matrix, screen);
        let world = self.scene.world();
        for element in &layout.elements {
            let clip = &layout.clips[element.clip];
            let Ok(entity) = world.get_entity(element.entity) else {
                continue;
            };
            if let Some(image) = entity.get::<Image>() {
                let tint = layout.tints.get(&element.entity);
                let tint = tint.copied().unwrap_or(Color::WHITE);
                self.image(image, image.color.tinted(tint), element, clip);
            }
            if let Some(text) = entity.get::<Text>() {
                self.text(text, element, clip);
            }
        }
    }

    fn image(&mut self, image: &Image, color: Color, element: &Element, clip: &[Vec4]) {
        if color.a <= 0.0 {
            return;
        }
        let assets = self.assets;
        let color = color.to_bytes();
        let (mut min, mut max) = (element.min, element.max);
        let texture = assets.texture(image.sprite.texture);
        let sprite = texture.and_then(|texture| texture.sprite(image.sprite.sprite));
        let mut pieces = match (texture, &sprite) {
            (Some(texture), Some(sprite)) => {
                self.begin(BatchTexture::Image(texture.clone()));
                let can_keep = matches!(image.image_type, ImageType::Simple | ImageType::Filled);
                if image.preserve_aspect && can_keep {
                    let original = Vec2::from(sprite.size());
                    let scale = (element.size() / original).min_element();
                    let margin = (element.size() - original * scale) / 2.0;
                    (min, max) = (min + margin, max - margin);
                }
                let unit = 100.0 / sprite.pixels_per_unit;
                match image.image_type {
                    ImageType::Simple | ImageType::Filled => vec![whole(sprite, min, max)],
                    ImageType::Sliced => sliced(sprite, min, max, unit),
                    ImageType::Tiled => tiled(sprite, min, max, unit),
                }
            }
            // The sprite was deleted. A white area would hide everything behind it.
            _ if !image.sprite.is_none() => return,
            _ => {
                self.begin(BatchTexture::Glyphs);
                let uv = self.text.white_uv();
                let uv = [uv.x, uv.y, uv.x, uv.y];
                vec![Piece { min, max, uv }]
            }
        };
        self.objects += 1;
        if image.image_type == ImageType::Filled {
            for piece in &mut pieces {
                *piece = filled(piece, image.fill_direction, image.fill_amount);
            }
        }
        for piece in pieces {
            self.piece(element.matrix, &piece, color, clip);
        }
    }

    fn text(&mut self, text: &Text, element: &Element, clip: &[Vec4]) {
        let Some(font) = self.assets.font(text.font.0) else {
            return;
        };
        if text.color.a <= 0.0 || text.text.is_empty() {
            return;
        }
        self.objects += 1;
        self.begin(BatchTexture::Glyphs);
        let size = element.size();
        let width = text.wrap.then_some(size.x);
        let layout = self
            .text
            .layout(font, &text.text, text.font_size, text.line_spacing, width);
        let scale = element.matrix.x_axis.truncate().length();
        let glyph_size = if self.overlay.is_some() {
            ui::glyph_size(text.font_size * scale)
        } else {
            let position = element.matrix.w_axis;
            let clip = self.from.projection * self.from.view * position;
            // Pixels on the screen per unit at this depth.
            let zoom = self.from.projection.y_axis.y * self.from.size.y / 2.0 / clip.w.max(0.01);
            ui::glyph_size_in_world(text.font_size * scale * zoom)
        };
        // Units of the canvas per pixel in the image with the letters.
        let unit = text.font_size / f32::from(glyph_size);
        let alignment = text.alignment.factors();
        let top = element.max.y - (size.y - layout.size.y) * alignment.y;
        let color = text.color.to_bytes();
        for glyph in &layout.glyphs {
            let Some(image) = self.text.glyph(font, glyph.id, glyph_size) else {
                continue;
            };
            let offset = layout.line_offset(glyph.line, size.x, alignment.x);
            let left = element.min.x + offset + glyph.position.x;
            let corner = vec2(left, top - glyph.position.y)
                + vec2(image.offset.x, -image.offset.y - image.size.y) * unit;
            let side = self.text.image_side();
            let (uv_min, uv_max) = (image.min / side, (image.min + image.size) / side);
            let mut piece = Piece {
                min: corner,
                max: corner + image.size * unit,
                uv: [uv_min.x, uv_min.y, uv_max.x, uv_max.y],
            };
            if self.overlay.is_some() {
                // Letters are sharp only if their pixels are those of the screen.
                let position = element.matrix.transform_point3(corner.extend(0.0));
                let moved = (position.round() - position) / scale.max(1e-6);
                let is_upright = element.matrix.x_axis.y == 0.0 && element.matrix.x_axis.x > 0.0;
                if is_upright {
                    piece.min += moved.truncate();
                    piece.max += moved.truncate();
                }
            }
            self.piece(element.matrix, &piece, color, clip);
        }
    }

    fn piece(&mut self, matrix: Mat4, piece: &Piece, color: [u8; 4], clip: &[Vec4]) {
        if piece.min.x >= piece.max.x || piece.min.y >= piece.max.y {
            return;
        }
        let corners = piece
            .corners()
            .map(|(corner, uv)| (matrix.transform_point3(corner.extend(0.0)), uv));
        let polygon = clipped(&corners, clip);
        if polygon.len() < 3 {
            return;
        }
        let first = self.vertices.len() as u32;
        let overlay = self.overlay;
        self.vertices
            .extend(polygon.iter().map(|(position, uv)| SpriteVertex {
                position: match overlay {
                    Some(screen) => vec3(
                        position.x / screen.x * 2.0 - 1.0,
                        position.y / screen.y * 2.0 - 1.0,
                        0.5,
                    ),
                    None => *position,
                },
                uv: *uv,
                color,
            }));
        for index in 2..polygon.len() as u32 {
            self.indices
                .extend([first, first + index - 1, first + index]);
        }
    }
}

type Corner = (Vec3, Vec2);

/// The part of a polygon on the inner side of all planes.
fn clipped<'a>(corners: &'a [Corner], planes: &[Vec4]) -> Cow<'a, [Corner]> {
    let mut polygon = Cow::Borrowed(corners);
    for plane in planes {
        let distance = |corner: &Corner| plane.dot(corner.0.extend(1.0));
        if polygon.iter().all(|corner| distance(corner) >= 0.0) {
            continue;
        }
        let mut result = Vec::with_capacity(polygon.len() + 1);
        for (index, corner) in polygon.iter().enumerate() {
            let next = &polygon[(index + 1) % polygon.len()];
            let (here, there) = (distance(corner), distance(next));
            if here >= 0.0 {
                result.push(*corner);
            }
            if (here >= 0.0) != (there >= 0.0) {
                let share = here / (here - there);
                result.push((corner.0.lerp(next.0, share), corner.1.lerp(next.1, share)));
            }
        }
        polygon = Cow::Owned(result);
    }
    polygon
}

fn whole(sprite: &SpriteView<'_>, min: Vec2, max: Vec2) -> Piece {
    Piece {
        min,
        max,
        uv: sprite.uv(),
    }
}

/// Nine pieces, of which the corners keep their size. `unit` is the size of a pixel.
fn sliced(sprite: &SpriteView<'_>, min: Vec2, max: Vec2, unit: f32) -> Vec<Piece> {
    let border = sprite.border;
    let stops = |low: u32, high: u32, min: f32, max: f32| {
        let (low, high) = (low as f32 * unit, high as f32 * unit);
        // Borders that are larger than the sprite become smaller.
        let scale = ((max - min) / (low + high).max(1e-6)).min(1.0);
        [min, min + low * scale, max - high * scale, max]
    };
    let x = stops(border.left, border.right, min.x, max.x);
    let y = stops(border.bottom, border.top, min.y, max.y);
    let [left, top, right, bottom] = sprite.uv();
    let [width, height] = sprite.texture_size.map(|side| side as f32);
    let u = [
        left,
        left + border.left as f32 / width,
        right - border.right as f32 / width,
        right,
    ];
    let v = [
        bottom,
        bottom - border.bottom as f32 / height,
        top + border.top as f32 / height,
        top,
    ];
    let piece = |column: usize, row: usize| Piece {
        min: vec2(x[column], y[row]),
        max: vec2(x[column + 1], y[row + 1]),
        uv: [u[column], v[row + 1], u[column + 1], v[row]],
    };
    (0..3)
        .flat_map(|row| (0..3).map(move |column| (column, row)))
        .map(|(column, row)| piece(column, row))
        .collect()
}

/// Repeats the sprite from the bottom left corner. `unit` is the size of a pixel.
fn tiled(sprite: &SpriteView<'_>, min: Vec2, max: Vec2, unit: f32) -> Vec<Piece> {
    let size = max - min;
    let mut tile = vec2(sprite.rect.width as f32, sprite.rect.height as f32) * unit;
    let count = (size / tile).element_product();
    if count > MAX_TILES {
        tile *= (count / MAX_TILES).sqrt();
    }
    let counts = (size / tile - 1e-4).ceil().max(Vec2::ZERO);
    let [left, top, right, bottom] = sprite.uv();
    let mut pieces = Vec::new();
    for row in 0..counts.y as u32 {
        for column in 0..counts.x as u32 {
            let corner = min + vec2(column as f32, row as f32) * tile;
            // The last ones are cut off.
            let shown = ((max - corner) / tile).min(Vec2::ONE);
            pieces.push(Piece {
                min: corner,
                max: corner + tile * shown,
                uv: [
                    left,
                    bottom + (top - bottom) * shown.y,
                    left + (right - left) * shown.x,
                    bottom,
                ],
            });
        }
    }
    pieces
}

/// The first part of a piece. `amount` goes from 0 to 1.
fn filled(piece: &Piece, direction: FillDirection, amount: f32) -> Piece {
    let amount = amount.clamp(0.0, 1.0);
    let (start, end) = if direction.is_reversed() {
        (1.0 - amount, 1.0)
    } else {
        (0.0, amount)
    };
    let between = |a: f32, b: f32| [a + (b - a) * start, a + (b - a) * end];
    let mut result = *piece;
    let [left, top, right, bottom] = piece.uv;
    if direction.is_vertical() {
        [result.min.y, result.max.y] = between(piece.min.y, piece.max.y);
        [result.uv[3], result.uv[1]] = between(bottom, top);
    } else {
        [result.min.x, result.max.x] = between(piece.min.x, piece.max.x);
        [result.uv[0], result.uv[2]] = between(left, right);
    }
    result
}

#[cfg(test)]
mod tests {
    use engine_assets::BuiltinSprite;
    use glam::vec4;

    use super::*;
    use crate::{
        components::Transform,
        render::{self, game_view},
        templates::ObjectTemplate,
    };

    fn scene() -> Scene {
        let registry = Arc::new(crate::ComponentRegistry::with_engine_components());
        let mut scene = Scene::new(registry);
        ObjectTemplate::Camera.create(&mut scene, None);
        scene.world_mut().insert_resource(SortingLayers(vec![
            "Background".to_owned(),
            "Default".to_owned(),
        ]));
        scene
    }

    fn add_sprite(scene: &mut Scene, sprite: BuiltinSprite, z: f32) -> crate::ObjectId {
        let id = scene.create(sprite.name(), None);
        scene.add_component(id, "engine.sprite_renderer");
        scene.edit_component(id, |renderer: &mut SpriteRenderer| {
            renderer.sprite = sprite.into();
        });
        scene.edit_component(id, |t: &mut Transform| t.position = vec3(0.0, 0.0, z));
        id
    }

    fn geometry(scene: &Scene) -> SpriteGeometry {
        game_view(scene, vec2(200.0, 100.0))
            .unwrap()
            .contents
            .sprites
    }

    #[test]
    fn sprites_are_sorted_and_batched() {
        let mut scene = scene();
        let near = add_sprite(&mut scene, BuiltinSprite::Square, 5.0);
        let far = add_sprite(&mut scene, BuiltinSprite::Circle, 9.0);
        let behind = add_sprite(&mut scene, BuiltinSprite::Knob, -5.0);
        let depths = |scene: &Scene| -> Vec<f32> {
            let vertices = geometry(scene).vertices;
            vertices.iter().step_by(4).map(|v| v.position.z).collect()
        };
        assert_eq!(depths(&scene), [9.0, 5.0]);
        // Both are in the same image.
        assert_eq!(geometry(&scene).batches.len(), 1);
        scene.edit_component(near, |renderer: &mut SpriteRenderer| {
            renderer.order_in_layer = -1;
        });
        assert_eq!(depths(&scene), [5.0, 9.0]);
        scene.edit_component(far, |renderer: &mut SpriteRenderer| {
            renderer.sorting_layer = "Background".to_owned();
        });
        assert_eq!(depths(&scene), [9.0, 5.0]);
        scene.edit_component(behind, |t: &mut Transform| t.position.z = 7.0);
        assert_eq!(geometry(&scene).batches.len(), 2);
        assert_eq!(geometry(&scene).objects, 3);
    }

    #[test]
    fn canvases_cover_the_screen() {
        let mut scene = scene();
        let canvas = scene.create("Canvas", None);
        scene.add_component(canvas, ui::CANVAS);
        let image = scene.create("Image", Some(canvas));
        scene.add_component(image, "engine.image");
        scene.edit_component(image, |rect: &mut RectTransform| {
            *rect = RectTransform::stretched(0.0);
        });
        let text = scene.create("Text", Some(image));
        scene.add_component(text, "engine.text");
        let result = geometry(&scene);
        // Plain images and text are drawn together.
        let [batch] = &result.batches[..] else {
            panic!("{:?}", result.batches);
        };
        assert!(batch.is_overlay && matches!(batch.texture, SpriteTexture::Glyphs(_)));
        assert_eq!(result.vertices[0].position, vec3(-1.0, -1.0, 0.5));
        assert_eq!(result.vertices[2].position, vec3(1.0, 1.0, 0.5));
        assert_eq!(result.objects, 2);
        assert_eq!(result.vertices.len(), 4 + 7 * 4);

        // In the Scene window it is an object with one unit per pixel.
        let view = render::collect(
            &scene,
            render::ViewPoint {
                view: Mat4::IDENTITY,
                projection: Mat4::IDENTITY,
                size: Vec2::ONE,
            },
            ScreenCanvases::InWorld(vec2(200.0, 100.0)),
        );
        assert_eq!(view.sprites.vertices[2].position, vec3(200.0, 100.0, 0.0));
        assert!(!view.sprites.batches[0].is_overlay);
    }

    #[test]
    fn slices_keep_their_corners() {
        let assets = engine_assets::AssetLibrary::default();
        let panel = SpriteReference::from(BuiltinSprite::Panel);
        let sprite = panel.get(&assets).unwrap();
        let pieces = sliced(&sprite, Vec2::ZERO, vec2(100.0, 50.0), 1.0);
        assert_eq!(pieces.len(), 9);
        assert_eq!(
            (pieces[0].min, pieces[0].max),
            (Vec2::ZERO, vec2(10.0, 10.0))
        );
        assert_eq!(
            (pieces[4].min, pieces[4].max),
            (vec2(10.0, 10.0), vec2(90.0, 40.0))
        );
        // Too small for its borders.
        let pieces = sliced(&sprite, Vec2::ZERO, vec2(10.0, 50.0), 1.0);
        assert_eq!(pieces[0].max.x, 5.0);

        let pieces = tiled(&sprite, Vec2::ZERO, vec2(80.0, 32.0), 1.0);
        assert_eq!(pieces.len(), 3);
        assert_eq!(pieces[2].max, vec2(80.0, 32.0));
        let shown = (pieces[2].uv[2] - pieces[2].uv[0]) / (pieces[0].uv[2] - pieces[0].uv[0]);
        assert!((shown - 0.5).abs() < 1e-3);
        assert!(tiled(&sprite, Vec2::ZERO, Vec2::splat(1e5), 1.0).len() < 5000);
    }

    #[test]
    fn polygons_are_clipped() {
        let corner = |x, y| (vec3(x, y, 0.0), vec2(x, y));
        let square = [
            corner(0.0, 0.0),
            corner(1.0, 0.0),
            corner(1.0, 1.0),
            corner(0.0, 1.0),
        ];
        assert!(matches!(
            clipped(&square, &[vec4(1.0, 0.0, 0.0, 0.0)]),
            Cow::Borrowed(_)
        ));
        let half = clipped(&square, &[vec4(-1.0, 0.0, 0.0, 0.25)]);
        assert_eq!(half.len(), 4);
        assert!(half.iter().all(|(p, uv)| p.x <= 0.25 && p.x == uv.x));
        assert!(clipped(&square, &[vec4(1.0, 0.0, 0.0, -2.0)]).is_empty());
    }

    #[test]
    fn images_fill_in_every_direction() {
        let piece = Piece {
            min: Vec2::ZERO,
            max: vec2(10.0, 10.0),
            uv: [0.0, 0.0, 1.0, 1.0],
        };
        let right = filled(&piece, FillDirection::RightToLeft, 0.25);
        assert_eq!((right.min.x, right.uv[0]), (7.5, 0.75));
        let bottom = filled(&piece, FillDirection::BottomToTop, 0.25);
        assert_eq!((bottom.max.y, bottom.uv[1]), (2.5, 0.75));
    }
}
