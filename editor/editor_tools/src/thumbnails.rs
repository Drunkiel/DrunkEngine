//! Images of the project in the user interface of the editor.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use egui::{Color32, ColorImage, Context, Id, Painter, Rect, TextureHandle, TextureId, pos2, vec2};
use engine_editor::engine_assets::{
    AssetLibrary, Filter, Pixels, SpriteView, TextureAsset, TextureSettings,
};

/// Large enough for icons and previews.
const MAX_SIDE: u32 = 256;
/// Loading more images than this in one frame would stop the editor.
const TIME_PER_FRAME: Duration = Duration::from_millis(30);

#[derive(Clone, Default)]
struct Thumbnails {
    textures: HashMap<u64, TextureHandle>,
    /// The frame in which images were loaded last, and how long that took.
    loaded_in: u64,
    loading_time: Duration,
}

/// A small version of an image. `None` until it is loaded.
fn thumbnail(ctx: &Context, texture: &TextureAsset) -> Option<TextureId> {
    let id = Id::new("asset_thumbnails");
    let mut cache =
        ctx.data_mut(|data| std::mem::take(data.get_temp_mut_or_default::<Thumbnails>(id)));
    let frame = ctx.cumulative_frame_nr();
    if cache.loaded_in != frame {
        cache.loaded_in = frame;
        cache.loading_time = Duration::ZERO;
    }
    if !cache.textures.contains_key(&texture.version) {
        if cache.loading_time < TIME_PER_FRAME {
            let start = Instant::now();
            let handle = load(ctx, texture, MAX_SIDE);
            cache.textures.insert(texture.version, handle);
            cache.loading_time += start.elapsed();
        } else {
            ctx.request_repaint();
        }
    }
    let result = cache.textures.get(&texture.version).map(TextureHandle::id);
    ctx.data_mut(|data| data.insert_temp(id, cache));
    result
}

/// Uploads an image for the user interface. Broken images become transparent.
pub fn load(ctx: &Context, texture: &TextureAsset, max_side: u32) -> TextureHandle {
    let pixels = texture.load(max_side).unwrap_or_else(|error| {
        log::error!("could not load the image {}: {error}", texture.name);
        Pixels {
            size: [1, 1],
            rgba: vec![0; 4],
        }
    });
    let options = egui::TextureOptions {
        magnification: match texture.settings.filter {
            Filter::Point => egui::TextureFilter::Nearest,
            Filter::Bilinear => egui::TextureFilter::Linear,
        },
        ..egui::TextureOptions::LINEAR
    };
    let size = pixels.size.map(|side| side as usize);
    let image = ColorImage::from_rgba_unmultiplied(size, &pixels.rgba);
    ctx.load_texture(&texture.name, image, options)
}

/// Removes images that are not used any more.
pub fn clean(ctx: &Context, assets: &AssetLibrary) {
    let id = Id::new("asset_thumbnails");
    ctx.data_mut(|data| {
        let cache = data.get_temp_mut_or_default::<Thumbnails>(id);
        let used: Vec<_> = assets.textures().iter().map(|t| t.version).collect();
        cache.textures.retain(|version, _| used.contains(version));
    });
}

/// Draws a sprite as large as possible in the middle of `rect`.
pub fn paint_sprite(
    painter: &Painter,
    rect: Rect,
    texture: &TextureAsset,
    sprite: &SpriteView<'_>,
) {
    let Some(image) = thumbnail(painter.ctx(), texture) else {
        return;
    };
    let size = vec2(sprite.rect.width as f32, sprite.rect.height as f32);
    // Tiny images are enlarged, but not so much that they look broken.
    let scale = (rect.size() / size).min_elem().min(8.0);
    let [left, top, right, bottom] = sprite.uv();
    let uv = Rect::from_min_max(pos2(left, top), pos2(right, bottom));
    let place = Rect::from_center_size(rect.center(), size * scale);
    painter.image(image, place, uv, Color32::WHITE);
}

/// Like [`paint_sprite`], for the whole image.
pub fn paint_texture(painter: &Painter, rect: Rect, texture: &TextureAsset) {
    let whole = TextureSettings::default();
    let view = SpriteView {
        name: &texture.name,
        rect: engine_editor::engine_assets::SpriteRect::new(0, 0, texture.size[0], texture.size[1]),
        pivot: whole.pivot,
        border: whole.border,
        pixels_per_unit: whole.pixels_per_unit,
        texture_size: texture.size,
    };
    paint_sprite(painter, rect, texture, &view);
}

/// Shows where an image is transparent.
pub fn paint_checkerboard(painter: &Painter, rect: Rect) {
    const CELL: f32 = 8.0;
    painter.rect_filled(rect, 0.0, Color32::from_gray(0x50));
    let visible = rect.intersect(painter.clip_rect());
    if !visible.is_positive() {
        return;
    }
    let first = ((visible.min - rect.min) / CELL).floor();
    let last = ((visible.max - rect.min) / CELL).ceil();
    for row in first.y as i32..last.y as i32 {
        for column in first.x as i32..last.x as i32 {
            if (row + column) % 2 == 0 {
                let corner = rect.min + vec2(column as f32, row as f32) * CELL;
                let cell = Rect::from_min_size(corner, vec2(CELL, CELL)).intersect(rect);
                painter.rect_filled(cell, 0.0, Color32::from_gray(0x5c));
            }
        }
    }
}
