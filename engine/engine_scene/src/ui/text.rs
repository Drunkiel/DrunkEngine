//! Places the letters of texts, and draws them into an image for the GPU.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

use ab_glyph::{Font, GlyphId, PxScale, ScaleFont};
use bevy_ecs::resource::Resource;
use engine_assets::FontAsset;
use glam::{Vec2, vec2};

/// Larger letters are drawn with this size and enlarged.
const MAX_GLYPH_SIZE: f32 = 256.0;
const FIRST_SIDE: u32 = 512;
const MAX_SIDE: u32 = 4096;
/// Texts that were not drawn for this many pictures are forgotten.
const MAX_UNUSED: u64 = 240;
/// Empty pixels around letters, so that they do not run into each other.
const GAP: u32 = 1;
/// The side of the opaque square in the corner, for rectangles without a sprite. They
/// can then be drawn together with text.
const WHITE_SIDE: u32 = 4;

/// The letters used so far, as an image with one byte per pixel.
#[derive(Debug)]
pub struct GlyphImage {
    /// Different for every image.
    pub version: u64,
    /// Width and height.
    pub side: u32,
    pub coverage: Vec<u8>,
}

/// Where letters are, relative to the top left corner of the text, with Y down.
#[derive(Debug, Default)]
pub(crate) struct TextLayout {
    pub glyphs: Vec<PlacedGlyph>,
    pub size: Vec2,
    /// The width of every line.
    line_widths: Vec<f32>,
}

#[derive(Debug)]
pub(crate) struct PlacedGlyph {
    pub id: GlyphId,
    pub line: u32,
    /// The start of the letter on its baseline.
    pub position: Vec2,
}

impl TextLayout {
    /// How far a line has to move to the right. `alignment` goes from 0 to 1.
    pub fn line_offset(&self, line: u32, width: f32, alignment: f32) -> f32 {
        let used = self.line_widths.get(line as usize).copied().unwrap_or(0.0);
        (width - used) * alignment
    }
}

/// A letter in the image. All values are in pixels, with Y down.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ImageGlyph {
    /// The corner of the letter relative to its position on the baseline.
    pub offset: Vec2,
    pub min: Vec2,
    pub size: Vec2,
}

/// Remembers texts and letters from one picture to the next.
#[derive(Resource, Default)]
pub struct TextCache(Mutex<TextSystem>);

impl TextCache {
    pub(crate) fn lock(&self) -> MutexGuard<'_, TextSystem> {
        // After a panic the contents are still usable; at worst, letters are missing.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Default)]
pub(crate) struct TextSystem {
    layouts: HashMap<u64, (Arc<TextLayout>, u64)>,
    /// Counts pictures.
    time: u64,
    atlas: Atlas,
}

impl TextSystem {
    /// Call before drawing a picture.
    pub fn begin(&mut self) {
        self.time += 1;
        let time = self.time;
        if time.is_multiple_of(MAX_UNUSED) {
            self.layouts
                .retain(|_, (_, used)| time - *used < MAX_UNUSED);
        }
    }

    /// Without a `width`, only line breaks in the text start a new line.
    pub fn layout(
        &mut self,
        font: &Arc<FontAsset>,
        text: &str,
        size: f32,
        line_spacing: f32,
        width: Option<f32>,
    ) -> Arc<TextLayout> {
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        self.atlas.font_index(font).hash(&mut hasher);
        [size, line_spacing, width.unwrap_or(-1.0)]
            .map(f32::to_bits)
            .hash(&mut hasher);
        let time = self.time;
        let (layout, used) = self
            .layouts
            .entry(hasher.finish())
            .or_insert_with(|| (Arc::new(place(font, text, size, line_spacing, width)), time));
        *used = time;
        layout.clone()
    }

    /// The image of a letter with a font size in pixels. `None` for letters without a
    /// shape, and if there is no space left.
    pub fn glyph(&mut self, font: &Arc<FontAsset>, id: GlyphId, size: u16) -> Option<ImageGlyph> {
        self.atlas.glyph(font, id, size)
    }

    /// Some letters did not fit. Draw the picture again after this returned `true`.
    pub fn grow_if_full(&mut self) -> bool {
        self.atlas.grow_if_full(self.time)
    }

    /// The image with everything that `glyph` returned.
    pub fn image(&mut self) -> Arc<GlyphImage> {
        self.atlas.image()
    }

    /// The width and height of the image.
    pub fn image_side(&self) -> f32 {
        self.atlas.side as f32
    }

    /// The middle of an opaque area.
    pub fn white_uv(&self) -> Vec2 {
        Vec2::splat(WHITE_SIDE as f32 / 2.0 / self.image_side())
    }
}

/// The font size with which letters of this size in pixels are drawn.
pub(crate) fn glyph_size(pixels: f32) -> u16 {
    pixels.round().clamp(1.0, MAX_GLYPH_SIZE) as u16
}

/// Like [`glyph_size`], for texts whose size on the screen changes all the time. There are
/// only a few sizes, so that letters are not drawn again in every frame.
pub(crate) fn glyph_size_in_world(pixels: f32) -> u16 {
    const STEPS: f32 = 3.0;
    let step = (pixels.clamp(6.0, MAX_GLYPH_SIZE).log2() * STEPS).ceil();
    glyph_size((step / STEPS).exp2())
}

/// Fonts are measured by the height of a line here, not by the usual font size.
fn scale_of(font: &FontAsset, size: f32) -> PxScale {
    let units = font.font.units_per_em().unwrap_or(1000.0);
    PxScale::from(size * font.font.height_unscaled() / units)
}

fn place(
    font: &FontAsset,
    text: &str,
    size: f32,
    line_spacing: f32,
    width: Option<f32>,
) -> TextLayout {
    let scaled = font.font.as_scaled(scale_of(font, size));
    let line_height = (scaled.height() + scaled.line_gap()) * line_spacing;
    let mut layout = TextLayout::default();
    let mut lines = 0;
    for paragraph in text.split('\n') {
        // The glyphs of the current line, and where the last word in it starts.
        let mut line_start = layout.glyphs.len();
        let mut word_start = line_start;
        let mut x = 0.0;
        // Without the spaces at the end.
        let mut line_width = 0.0;
        let mut width_before_word = 0.0;
        let mut previous = None;
        for letter in paragraph.chars().filter(|letter| *letter != '\r') {
            let id = scaled.glyph_id(letter);
            if let Some(previous) = previous {
                x += scaled.kern(previous, id);
            }
            previous = Some(id);
            let advance = scaled.h_advance(id);
            let is_space = letter.is_whitespace();
            if !is_space
                && let Some(width) = width
                && x + advance > width + 1e-3
                && layout.glyphs.len() > line_start
            {
                // Move the word to the next line, or a part of it if it is too long.
                let split = if word_start > line_start {
                    word_start
                } else {
                    layout.glyphs.len()
                };
                let start_x = layout.glyphs.get(split).map_or(x, |g| g.position.x);
                layout.line_widths.push(if split == word_start {
                    width_before_word
                } else {
                    line_width
                });
                lines += 1;
                for glyph in &mut layout.glyphs[split..] {
                    glyph.position.x -= start_x;
                    glyph.line = lines;
                }
                x -= start_x;
                line_start = split;
                word_start = split;
                width_before_word = 0.0;
            }
            if is_space {
                x += advance;
                word_start = layout.glyphs.len();
                width_before_word = line_width;
                continue;
            }
            layout.glyphs.push(PlacedGlyph {
                id,
                line: lines,
                position: vec2(x, 0.0),
            });
            x += advance;
            line_width = x;
        }
        layout.line_widths.push(line_width);
        lines += 1;
    }
    for glyph in &mut layout.glyphs {
        glyph.position.y = scaled.ascent() + glyph.line as f32 * line_height;
    }
    layout.size = vec2(
        layout.line_widths.iter().copied().fold(0.0, f32::max),
        scaled.height() + (lines.max(1) - 1) as f32 * line_height,
    );
    layout
}

struct Atlas {
    side: u32,
    coverage: Vec<u8>,
    glyphs: HashMap<(usize, GlyphId, u16), Option<ImageGlyph>>,
    /// Never removed, so that their index stays the same.
    fonts: Vec<Arc<FontAsset>>,
    /// The next free place, and the height of the current row.
    next: [u32; 2],
    row_height: u32,
    is_full: bool,
    /// The picture for which it was cleared last.
    cleared_at: u64,
    /// `None` if letters were added since it was made.
    image: Option<Arc<GlyphImage>>,
}

impl Default for Atlas {
    fn default() -> Self {
        let mut atlas = Self {
            side: FIRST_SIDE,
            coverage: Vec::new(),
            glyphs: HashMap::new(),
            fonts: Vec::new(),
            next: [0; 2],
            row_height: 0,
            is_full: false,
            cleared_at: 0,
            image: None,
        };
        atlas.clear();
        atlas
    }
}

impl Atlas {
    fn clear(&mut self) {
        self.coverage = vec![0; (self.side * self.side) as usize];
        for y in 0..WHITE_SIDE {
            let start = (y * self.side) as usize;
            self.coverage[start..start + WHITE_SIDE as usize].fill(255);
        }
        self.glyphs.clear();
        self.next = [WHITE_SIDE + GAP, 0];
        self.row_height = WHITE_SIDE;
        self.is_full = false;
        self.image = None;
    }

    fn font_index(&mut self, font: &Arc<FontAsset>) -> usize {
        let known = self.fonts.iter().position(|other| Arc::ptr_eq(other, font));
        known.unwrap_or_else(|| {
            self.fonts.push(font.clone());
            self.fonts.len() - 1
        })
    }

    fn glyph(&mut self, font: &Arc<FontAsset>, id: GlyphId, size: u16) -> Option<ImageGlyph> {
        let key = (self.font_index(font), id, size);
        if let Some(glyph) = self.glyphs.get(&key) {
            return *glyph;
        }
        let glyph = id.with_scale(scale_of(font, f32::from(size)));
        let Some(outline) = font.font.outline_glyph(glyph) else {
            // A space, or a letter that the font draws as nothing.
            self.glyphs.insert(key, None);
            return None;
        };
        let bounds = outline.px_bounds();
        let (width, height) = (bounds.width().ceil() as u32, bounds.height().ceil() as u32);
        let Some([left, top]) = self.allocate(width, height) else {
            self.is_full = true;
            return None;
        };
        outline.draw(|x, y, coverage| {
            if x < width && y < height {
                let index = ((top + y) * self.side + left + x) as usize;
                self.coverage[index] = (coverage.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        });
        self.image = None;
        let glyph = ImageGlyph {
            offset: vec2(bounds.min.x, bounds.min.y),
            min: vec2(left as f32, top as f32),
            size: vec2(width as f32, height as f32),
        };
        self.glyphs.insert(key, Some(glyph));
        Some(glyph)
    }

    fn allocate(&mut self, width: u32, height: u32) -> Option<[u32; 2]> {
        let (width, height) = (width + GAP, height + GAP);
        if self.next[0] + width > self.side {
            self.next = [0, self.next[1] + self.row_height + GAP];
            self.row_height = 0;
        }
        if width > self.side || self.next[1] + height > self.side {
            return None;
        }
        let place = self.next;
        self.next[0] += width;
        self.row_height = self.row_height.max(height);
        Some(place)
    }

    fn grow_if_full(&mut self, time: u64) -> bool {
        if !self.is_full {
            return false;
        }
        if self.side == MAX_SIDE && self.cleared_at == time {
            // One picture needs more letters than there is space for. Some of them stay
            // invisible.
            self.is_full = false;
            return false;
        }
        // At the largest size, it helps to forget the letters of older pictures.
        self.side = (self.side * 2).min(MAX_SIDE);
        self.cleared_at = time;
        self.clear();
        true
    }

    fn image(&mut self) -> Arc<GlyphImage> {
        static NEXT_VERSION: AtomicU64 = AtomicU64::new(1);
        self.image
            .get_or_insert_with(|| {
                Arc::new(GlyphImage {
                    version: NEXT_VERSION.fetch_add(1, Ordering::Relaxed),
                    side: self.side,
                    coverage: self.coverage.clone(),
                })
            })
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use engine_assets::AssetLibrary;

    use super::*;

    fn font() -> Arc<FontAsset> {
        AssetLibrary::default().font(0).unwrap().clone()
    }

    fn lines(text: &str, width: Option<f32>) -> Vec<usize> {
        let layout = place(&font(), text, 20.0, 1.0, width);
        assert!(width.is_none_or(|width| layout.size.x <= width + 0.01));
        let mut counts = vec![0; layout.line_widths.len()];
        for glyph in &layout.glyphs {
            assert!(glyph.position.x >= -0.01);
            counts[glyph.line as usize] += 1;
        }
        counts
    }

    #[test]
    fn words_move_to_the_next_line() {
        assert_eq!(lines("one two three", None), [11]);
        assert_eq!(lines("one\n\ntwo", None), [3, 0, 3]);
        assert_eq!(lines("one two three", Some(80.0)), [6, 5]);
        assert_eq!(lines("one two three", Some(60.0)), [3, 3, 5]);
        // A word that is too long is divided.
        let parts = lines("mmmmmmmmmm", Some(60.0));
        assert!(parts.len() > 2 && parts.iter().sum::<usize>() == 10);
        assert_eq!(lines("", Some(60.0)), [0]);
    }

    #[test]
    fn letters_in_the_world_have_few_sizes() {
        let sizes: std::collections::BTreeSet<_> = (0..4000)
            .map(|pixels| glyph_size_in_world(pixels as f32 / 10.0))
            .collect();
        assert!(sizes.len() < 20, "{sizes:?}");
        assert_eq!(
            (glyph_size_in_world(16.0), glyph_size_in_world(17.0)),
            (16, 20)
        );
    }

    #[test]
    fn the_image_grows_with_the_letters() {
        let mut system = TextSystem::default();
        let font = font();
        let draw = |system: &mut TextSystem| {
            for size in [200, 201, 202] {
                for letter in 'A'..='Z' {
                    system.glyph(&font, font.font.glyph_id(letter), size);
                }
            }
        };
        draw(&mut system);
        let small = system.image();
        assert_eq!(small.side, FIRST_SIDE);
        while system.grow_if_full() {
            draw(&mut system);
        }
        let large = system.image();
        assert!(large.side > small.side && large.version != small.version);
        draw(&mut system);
        assert!(Arc::ptr_eq(&large, &system.image()));
        assert_eq!(large.coverage[0], 255);
    }
}
