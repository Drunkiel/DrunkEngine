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
use engine_assets::{AssetId, AssetLibrary, FontAsset, INTER};
use glam::{Vec2, vec2};

use super::{
    FontStyle, Text, TextOverflow, TextOverride,
    markup::{self, LetterSize, LetterStyle},
};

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
/// How much thicker letters can become in the image, in pixels, and in which steps.
pub(crate) const MAX_SPREAD: f32 = 8.0;
const SPREAD_STEPS: f32 = 4.0;
/// See [`GlyphStyle::spread`].
const BOLD_SPREAD: f32 = 0.022;
/// In spaces.
const TAB_WIDTH: f32 = 4.0;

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
    pub lines: Vec<Line>,
    /// Where writing goes on before every letter, and after the last one.
    pub carets: Vec<Caret>,
    /// The font size, which "Best Fit" may have chosen.
    pub font_size: f32,
    /// Those that the letters refer to.
    pub fonts: Vec<Arc<FontAsset>>,
    /// Whether a word did not fit into a line.
    has_divided_word: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Line {
    pub width: f32,
    pub top: f32,
    pub bottom: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Caret {
    pub line: u32,
    pub x: f32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct PlacedGlyph {
    pub id: GlyphId,
    /// The index in [`TextLayout::fonts`].
    pub font: u16,
    /// The size of this letter.
    pub size: f32,
    /// Instead of the color of the text.
    pub color: Option<[u8; 4]>,
    pub style: GlyphStyle,
    pub line: u32,
    /// The start of the letter on its baseline.
    pub position: Vec2,
}

/// Changes to a letter whose font has no variant for them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct GlyphStyle {
    pub make_bold: bool,
    pub make_italic: bool,
}

impl GlyphStyle {
    /// How much thicker letters become on each side, as a part of their size.
    pub fn spread(self) -> f32 {
        if self.make_bold { BOLD_SPREAD } else { 0.0 }
    }

    /// How far a letter moves to the right for every unit of its height.
    pub fn slant(self) -> f32 {
        if self.make_italic { 0.2 } else { 0.0 }
    }
}

impl TextLayout {
    /// How far a line has to move to the right. `alignment` goes from 0 to 1.
    pub fn line_offset(&self, line: u32, width: f32, alignment: f32) -> f32 {
        let used = self.lines.get(line as usize).map_or(0.0, |line| line.width);
        (width - used) * alignment
    }

    pub fn caret(&self, index: usize) -> Caret {
        let last = self.carets.last().copied().unwrap_or_default();
        self.carets.get(index).copied().unwrap_or(last)
    }

    /// The letter before which writing goes on at a place in the text. `offset` tells how far
    /// lines are moved to the right.
    pub fn index_at(&self, place: Vec2, offset: impl Fn(u32) -> f32) -> usize {
        let last = self.lines.len().saturating_sub(1);
        let line = self.lines.iter().position(|line| place.y < line.bottom);
        self.index_in_line(line.unwrap_or(last) as u32, place.x, offset)
    }

    /// Like [`Self::index_at`], for a line that is known.
    pub fn index_in_line(&self, line: u32, x: f32, offset: impl Fn(u32) -> f32) -> usize {
        let x = x - offset(line);
        let carets = self.carets.iter().enumerate();
        carets
            .filter(|(_, caret)| caret.line == line)
            .min_by(|a, b| (a.1.x - x).abs().total_cmp(&(b.1.x - x).abs()))
            .map_or(0, |(index, _)| index)
    }
}

/// What decides where the letters of a text are.
#[derive(Clone, Debug)]
pub(crate) struct TextRequest<'a> {
    pub text: &'a str,
    pub rich: bool,
    pub style: FontStyle,
    pub size: f32,
    pub line_spacing: f32,
    /// In hundredths of the font size.
    pub character_spacing: f32,
    /// Where lines end. Without it, only line breaks in the text start a new line.
    pub wrap_width: Option<f32>,
    pub justify: bool,
    /// Leaves out what is outside of this size.
    pub limit: Option<Vec2>,
    pub ellipsis: bool,
}

/// A font with those that replace it, in the order in which they are tried.
struct Family {
    regular: Vec<Arc<FontAsset>>,
    /// For every font its bold and italic variant.
    bold: Vec<Option<Arc<FontAsset>>>,
    italic: Vec<Option<Arc<FontAsset>>>,
}

impl Family {
    fn new(assets: &AssetLibrary, font: AssetId) -> Option<Self> {
        let first = assets.font(font)?;
        let mut regular = vec![first.clone()];
        let others = first.settings.fallbacks.iter().chain([&INTER]);
        for font in others.filter(|id| assets.has_font(**id)) {
            if let Some(font) = assets.font(*font)
                && !regular.iter().any(|other| other.id == font.id)
            {
                regular.push(font.clone());
            }
        }
        let variant = |id: Option<AssetId>| {
            let id = id.filter(|id| assets.has_font(*id))?;
            assets.font(id).cloned()
        };
        Some(Self {
            bold: regular.iter().map(|f| variant(f.settings.bold)).collect(),
            italic: regular.iter().map(|f| variant(f.settings.italic)).collect(),
            regular,
        })
    }

    fn all(&self) -> impl Iterator<Item = &Arc<FontAsset>> {
        let variants = self.bold.iter().chain(&self.italic).flatten();
        self.regular.iter().chain(variants)
    }

    /// The font that has a letter, and what it lacks for the style.
    fn choose(&self, letter: char, bold: bool, italic: bool) -> (&Arc<FontAsset>, GlyphStyle) {
        let has = |font: &Arc<FontAsset>| font.font.glyph_id(letter).0 != 0;
        for (index, regular) in self.regular.iter().enumerate() {
            let bold_font = self.bold[index].as_ref().filter(|f| bold && has(f));
            let italic_font = self.italic[index].as_ref().filter(|f| italic && has(f));
            if let Some(font) = bold_font {
                let style = GlyphStyle {
                    make_bold: false,
                    make_italic: italic,
                };
                return (font, style);
            }
            let font = italic_font.unwrap_or(regular);
            if has(font) {
                let style = GlyphStyle {
                    make_bold: bold,
                    make_italic: italic && italic_font.is_none(),
                };
                return (font, style);
            }
        }
        (&self.regular[0], GlyphStyle::default())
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

    /// `None` only if there are no fonts at all.
    pub fn layout(
        &mut self,
        assets: &AssetLibrary,
        font: AssetId,
        request: &TextRequest<'_>,
    ) -> Option<Arc<TextLayout>> {
        let family = Family::new(assets, font)?;
        let key = self.key(&family, request, None);
        Some(self.cached(key, || place(&family, request)))
    }

    /// The largest whole font size between `sizes` with which the text fits.
    fn best_fit(
        &mut self,
        assets: &AssetLibrary,
        font: AssetId,
        request: &TextRequest<'_>,
        area: Vec2,
        sizes: [f32; 2],
    ) -> Option<Arc<TextLayout>> {
        let family = Family::new(assets, font)?;
        let key = self.key(&family, request, Some((area, sizes)));
        Some(self.cached(key, || {
            let with_size = |size: f32| {
                let request = TextRequest {
                    size,
                    ..request.clone()
                };
                place(&family, &request)
            };
            let fits = |layout: &TextLayout| {
                !layout.has_divided_word && layout.size.cmple(area + 0.01).all()
            };
            let (mut low, mut high) = (sizes[0].min(sizes[1]).max(1.0), sizes[1].max(1.0));
            let largest = with_size(high);
            if fits(&largest) {
                return largest;
            }
            // `low` is used even if nothing fits.
            while high - low > 1.0 {
                let middle = ((low + high) / 2.0).round();
                if middle <= low || middle >= high {
                    break;
                }
                if fits(&with_size(middle)) {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            with_size(low)
        }))
    }

    fn key(
        &mut self,
        family: &Family,
        request: &TextRequest<'_>,
        fit: Option<(Vec2, [f32; 2])>,
    ) -> u64 {
        let mut hasher = DefaultHasher::new();
        for font in family.all() {
            self.atlas.font_index(font).hash(&mut hasher);
        }
        let TextRequest {
            text,
            rich,
            style,
            size,
            line_spacing,
            character_spacing,
            wrap_width,
            justify,
            limit,
            ellipsis,
        } = request;
        text.hash(&mut hasher);
        (rich, *style as u8, justify, ellipsis).hash(&mut hasher);
        let limit = limit.unwrap_or(Vec2::splat(-1.0));
        let (area, sizes) = fit.unwrap_or((Vec2::splat(-1.0), [0.0; 2]));
        [
            *size,
            *line_spacing,
            *character_spacing,
            wrap_width.unwrap_or(-1.0),
            limit.x,
            limit.y,
            area.x,
            area.y,
            sizes[0],
            sizes[1],
        ]
        .map(f32::to_bits)
        .hash(&mut hasher);
        hasher.finish()
    }

    fn cached(&mut self, key: u64, make: impl FnOnce() -> TextLayout) -> Arc<TextLayout> {
        let time = self.time;
        let (layout, used) = self
            .layouts
            .entry(key)
            .or_insert_with(|| (Arc::new(make()), time));
        *used = time;
        layout.clone()
    }

    /// The image of a letter with a font size in pixels, which is made thicker by `spread`
    /// pixels on each side. `None` for letters without a shape, and if there is no space left.
    pub fn glyph(
        &mut self,
        font: &Arc<FontAsset>,
        id: GlyphId,
        size: u16,
        spread: f32,
    ) -> Option<ImageGlyph> {
        self.atlas.glyph(font, id, size, spread)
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

/// The letters of a text component in an area. `text` can be something else than its own text,
/// for example what the player writes.
fn lay_out_text(
    system: &mut TextSystem,
    assets: &AssetLibrary,
    settings: &Text,
    text: &str,
    is_rich: bool,
    area: Vec2,
) -> Option<Arc<TextLayout>> {
    let is_limited = settings.overflow != TextOverflow::Overflow;
    let request = TextRequest {
        limit: is_limited.then_some(area),
        ..request(settings, text, is_rich, Some(area.x))
    };
    if settings.best_fit {
        let sizes = [settings.min_size, settings.max_size];
        let whole = TextRequest {
            limit: None,
            ..request.clone()
        };
        let layout = system.best_fit(assets, settings.font.0, &whole, area, sizes)?;
        if !is_limited {
            return Some(layout);
        }
        let request = TextRequest {
            size: layout.font_size,
            ..request
        };
        return system.layout(assets, settings.font.0, &request);
    }
    system.layout(assets, settings.font.0, &request)
}

/// The size of all of a text. Without a width, only line breaks in it start a new line.
pub(crate) fn text_size(
    system: &mut TextSystem,
    assets: &AssetLibrary,
    settings: &Text,
    text: &str,
    is_rich: bool,
    width: Option<f32>,
) -> Vec2 {
    let mut request = request(settings, text, is_rich, width);
    if settings.best_fit {
        request.size = settings.max_size;
    }
    let layout = system.layout(assets, settings.font.0, &request);
    layout.map_or(Vec2::ZERO, |layout| layout.size)
}

fn request<'a>(
    settings: &Text,
    text: &'a str,
    is_rich: bool,
    width: Option<f32>,
) -> TextRequest<'a> {
    TextRequest {
        text,
        rich: is_rich,
        style: settings.font_style,
        size: settings.font_size,
        line_spacing: settings.line_spacing,
        character_spacing: settings.character_spacing,
        wrap_width: width.filter(|_| settings.wrap),
        justify: settings.justify && settings.wrap,
        limit: None,
        ellipsis: settings.overflow == TextOverflow::Ellipsis,
    }
}

/// A text where it is shown in its element. Places are relative to the pivot of the element,
/// with Y up.
pub(crate) struct PlacedText {
    pub layout: Arc<TextLayout>,
    /// The top left corner of the area with the text.
    pub origin: Vec2,
    width: f32,
    alignment: f32,
    is_field: bool,
}

impl PlacedText {
    /// `min` and `max` are the corners of the element.
    pub fn new(
        system: &mut TextSystem,
        assets: &AssetLibrary,
        settings: &Text,
        shown: Option<&TextOverride>,
        [min, max]: [Vec2; 2],
    ) -> Option<Self> {
        let area = max - min;
        let alignment = settings.alignment.factors();
        let text = shown.map_or(&settings.text, |shown| &shown.text);
        let Some(field) = shown.and_then(|shown| shown.field.as_ref()) else {
            let layout = lay_out_text(system, assets, settings, text, settings.rich_text, area)?;
            let top = max.y - (area.y - layout.size.y) * alignment.y;
            return Some(Self {
                layout,
                origin: vec2(min.x, top),
                width: area.x,
                alignment: alignment.x,
                is_field: false,
            });
        };
        let settings = Text {
            best_fit: false,
            justify: false,
            overflow: TextOverflow::Overflow,
            wrap: settings.wrap && field.is_multi_line,
            ..settings.clone()
        };
        let layout = lay_out_text(system, assets, &settings, text, false, area)?;
        // What does not fit starts at the top left corner and is scrolled.
        let free = (area.y - layout.size.y).max(0.0);
        let top = max.y - free * alignment.y;
        Some(Self {
            layout,
            origin: vec2(min.x, top) + vec2(-field.scroll.x, field.scroll.y),
            width: area.x,
            alignment: alignment.x,
            is_field: true,
        })
    }

    /// How far a line is moved to the right.
    pub fn line_offset(&self, line: u32) -> f32 {
        let offset = self.layout.line_offset(line, self.width, self.alignment);
        if self.is_field {
            offset.max(0.0)
        } else {
            offset
        }
    }

    /// The bottom and the top of the place where writing goes on.
    pub fn caret(&self, index: usize) -> [Vec2; 2] {
        let caret = self.layout.caret(index);
        let line = self.layout.lines.get(caret.line as usize);
        let (top, bottom) = line.map_or((0.0, 0.0), |line| (line.top, line.bottom));
        let x = self.origin.x + self.line_offset(caret.line) + caret.x;
        [bottom, top].map(|y| vec2(x, self.origin.y - y))
    }

    /// The letter before which writing goes on at a place.
    pub fn index_at(&self, place: Vec2) -> usize {
        let place = vec2(place.x - self.origin.x, self.origin.y - place.y);
        self.layout.index_at(place, |line| self.line_offset(line))
    }

    /// The areas behind letters, one for every line.
    pub fn selection(&self, start: usize, end: usize) -> Vec<[Vec2; 2]> {
        let (first, last) = (self.layout.caret(start), self.layout.caret(end));
        (first.line..=last.line)
            .filter_map(|index| {
                let line = self.layout.lines.get(index as usize)?;
                let from = if index == first.line { first.x } else { 0.0 };
                let to = if index == last.line {
                    last.x
                } else {
                    // Empty lines are seen as well.
                    line.width.max(from) + self.layout.font_size * 0.25
                };
                let left = self.origin.x + self.line_offset(index);
                Some([
                    vec2(left + from, self.origin.y - line.bottom),
                    vec2(left + to, self.origin.y - line.top),
                ])
            })
            .collect()
    }
}

/// A letter before its line is known.
#[derive(Clone, Copy)]
struct Letter {
    letter: char,
    id: GlyphId,
    font: u16,
    size: f32,
    color: Option<[u8; 4]>,
    style: GlyphStyle,
    /// The distance to the letter before it, if that is in the same line.
    kern: f32,
    advance: f32,
}

impl Letter {
    fn is_space(&self) -> bool {
        self.letter.is_whitespace()
    }
}

/// Whether a new line can start between two letters without a space.
fn is_ideograph(letter: char) -> bool {
    matches!(u32::from(letter),
        0x2e80..=0x2fdf | 0x3040..=0x30ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff
        | 0xac00..=0xd7af | 0xf900..=0xfaff | 0x20000..=0x3ffff)
}

struct Letters<'a> {
    family: &'a Family,
    fonts: Vec<Arc<FontAsset>>,
    request: &'a TextRequest<'a>,
}

impl Letters<'_> {
    fn letter(&mut self, letter: char, style: LetterStyle, before: Option<&Letter>) -> Letter {
        let request = self.request;
        let (bold, italic) = (
            style.bold || request.style.is_bold(),
            style.italic || request.style.is_italic(),
        );
        let size = match style.size {
            None => request.size,
            Some(LetterSize::Units(size)) => size,
            Some(LetterSize::Relative(factor)) => request.size * factor,
        };
        let is_control = letter.is_control();
        // Tabs are as wide as some spaces.
        let shown = if is_control { ' ' } else { letter };
        let (font, glyph_style) = self.family.choose(shown, bold, italic);
        let known = self.fonts.iter().position(|other| Arc::ptr_eq(other, font));
        let index = known.unwrap_or_else(|| {
            self.fonts.push(font.clone());
            self.fonts.len() - 1
        });
        let index = index as u16;
        let scaled = font.font.as_scaled(scale_of(font, size));
        let id = scaled.glyph_id(shown);
        let spacing = request.character_spacing / 100.0 * size;
        let advance = match letter {
            '\t' => scaled.h_advance(id) * TAB_WIDTH,
            _ if is_control => 0.0,
            _ => (scaled.h_advance(id) + glyph_style.spread() * size + spacing).max(0.0),
        };
        let kern = before
            .filter(|before| before.font == index && before.size == size)
            .map_or(0.0, |before| scaled.kern(before.id, id));
        Letter {
            letter,
            id,
            font: index,
            size,
            color: style.color,
            style: glyph_style,
            kern,
            advance,
        }
    }
}

/// Which letters are in a line, and whether the text goes on after it without a line break.
struct Range {
    start: usize,
    end: usize,
    is_wrapped: bool,
}

fn place(family: &Family, request: &TextRequest<'_>) -> TextLayout {
    let mut source = Letters {
        family,
        fonts: Vec::new(),
        request,
    };
    let styled = if request.rich {
        markup::parse(request.text)
    } else {
        let style = LetterStyle::default();
        request.text.chars().map(|letter| (letter, style)).collect()
    };
    let mut letters: Vec<Letter> = Vec::with_capacity(styled.len() + 1);
    for (letter, style) in styled {
        let letter = source.letter(letter, style, letters.last());
        letters.push(letter);
    }
    let (mut ranges, has_divided_word) = divide(&letters, request.wrap_width);

    // The metrics of lines are those of the first font, so that a letter from another font
    // does not move them.
    let font = &family.regular[0];
    let metrics = |range: &Range| {
        let sizes = letters[range.start..range.end].iter().map(|l| l.size);
        let size = sizes.reduce(f32::max).unwrap_or(request.size);
        let scaled = font.font.as_scaled(scale_of(font, size));
        [scaled.ascent(), -scaled.descent(), scaled.line_gap()]
    };
    let mut baselines = Vec::with_capacity(ranges.len());
    let mut lines = Vec::with_capacity(ranges.len());
    let mut baseline = 0.0;
    let mut below = None;
    for range in &ranges {
        let [ascent, descent, gap] = metrics(range);
        baseline += match below.replace(descent) {
            Some(below) => (below + gap + ascent) * request.line_spacing,
            None => ascent,
        };
        baselines.push(baseline);
        lines.push(Line {
            width: 0.0,
            top: baseline - ascent,
            bottom: baseline + descent,
        });
    }

    let limit = request.limit.unwrap_or(Vec2::INFINITY);
    let fitting = lines.iter().filter(|line| line.bottom <= limit.y + 0.01);
    let shown = fitting.count().max(1).min(lines.len());
    let is_shortened = shown < lines.len();
    lines.truncate(shown);
    ranges.truncate(shown);

    let mut layout = TextLayout {
        lines,
        font_size: request.size,
        has_divided_word,
        ..Default::default()
    };
    let count = letters.len();
    for (index, range) in ranges.iter().enumerate() {
        let is_cut = is_shortened && index + 1 == shown;
        let range = (index as u32, range);
        place_line(&mut source, &mut layout, &letters, range, limit.x, is_cut);
    }
    // After the last letter, or for letters that are not shown.
    let last = layout.carets.last().copied().unwrap_or_default();
    let end = layout
        .carets
        .len()
        .checked_sub(1)
        .and_then(|index| letters.get(index))
        .map_or(0.0, |letter| {
            if letter.letter == '\n' {
                0.0
            } else {
                letter.advance
            }
        });
    let last = match ranges.last() {
        // An empty line at the end has no letters.
        Some(range) if range.start == range.end => Caret {
            line: ranges.len() as u32 - 1,
            x: 0.0,
        },
        _ => Caret {
            x: last.x + end,
            ..last
        },
    };
    layout.carets.resize(count + 1, last);
    for glyph in &mut layout.glyphs {
        glyph.position.y = baselines[glyph.line as usize];
    }
    layout.fonts = source.fonts;
    layout.size = vec2(
        layout
            .lines
            .iter()
            .map(|line| line.width)
            .fold(0.0, f32::max),
        layout.lines.last().map_or(0.0, |line| line.bottom),
    );
    layout
}

/// Finds the lines, and whether a word had to be divided.
fn divide(letters: &[Letter], width: Option<f32>) -> (Vec<Range>, bool) {
    let mut ranges = Vec::new();
    let mut has_divided_word = false;
    let mut start = 0;
    // Where the next line can start.
    let mut split = 0;
    let mut x = 0.0;
    let mut index = 0;
    while index < letters.len() {
        let letter = &letters[index];
        if letter.letter == '\n' {
            ranges.push(Range {
                start,
                end: index + 1,
                is_wrapped: false,
            });
            index += 1;
            (start, split, x) = (index, index, 0.0);
            continue;
        }
        if index > start {
            let before = &letters[index - 1];
            let is_possible = before.is_space()
                || (!letter.is_space()
                    && (is_ideograph(before.letter) || is_ideograph(letter.letter)));
            if is_possible {
                split = index;
            }
            x += letter.kern;
        }
        let is_too_long = width.is_some_and(|width| x + letter.advance > width + 1e-3);
        if is_too_long && !letter.is_space() && index > start {
            // Move the word to the next line, or a part of it if it is too long.
            if split <= start {
                split = index;
                has_divided_word = true;
            }
            ranges.push(Range {
                start,
                end: split,
                is_wrapped: true,
            });
            (start, index, x) = (split, split, 0.0);
            continue;
        }
        x += letter.advance;
        index += 1;
    }
    ranges.push(Range {
        start,
        end: letters.len(),
        is_wrapped: false,
    });
    (ranges, has_divided_word)
}

/// Adds the letters of the next line. `max_width` is where they are cut off.
fn place_line(
    source: &mut Letters<'_>,
    layout: &mut TextLayout,
    letters: &[Letter],
    (line, range): (u32, &Range),
    max_width: f32,
    is_cut: bool,
) {
    let request = source.request;
    let all = &letters[range.start..range.end];
    let visible = all.iter().rposition(|letter| !letter.is_space());
    let visible = visible.map_or(0, |index| index + 1);
    let distance = |index: usize| if index == 0 { 0.0 } else { all[index].kern };
    let natural: f32 = (0..visible).map(|i| distance(i) + all[i].advance).sum();

    // Spaces between words become wider.
    let mut extra = 0.0;
    if request.justify
        && range.is_wrapped
        && let Some(width) = request.wrap_width
    {
        let spaces = all[..visible].iter().filter(|l| l.is_space()).count();
        if spaces > 0 {
            extra = ((width - natural) / spaces as f32).max(0.0);
        }
    }

    let is_too_long = natural > max_width + 0.01;
    let mut end = visible;
    let mut dots = None;
    if is_cut || is_too_long {
        let mut limit = max_width;
        if request.ellipsis {
            let style = all[..visible]
                .last()
                .map_or(LetterStyle::default(), |last| LetterStyle {
                    size: Some(LetterSize::Units(last.size)),
                    color: last.color,
                    ..Default::default()
                });
            let letter = source.letter('…', style, None);
            limit -= letter.advance;
            dots = Some(letter);
        }
        let mut width = 0.0;
        end = (0..visible)
            .take_while(|index| {
                width += distance(*index) + all[*index].advance;
                width <= limit + 0.01
            })
            .count();
        if dots.is_some() {
            while end > 0 && all[end - 1].is_space() {
                end -= 1;
            }
        }
    }

    let mut x = 0.0;
    let mut used = 0.0;
    let glyph = |letter: &Letter, x: f32| PlacedGlyph {
        id: letter.id,
        font: letter.font,
        size: letter.size,
        color: letter.color,
        style: letter.style,
        line,
        position: vec2(x, 0.0),
    };
    for (index, letter) in all.iter().enumerate() {
        if index < end || end == visible {
            x += distance(index);
        }
        layout.carets.push(Caret { line, x });
        if index >= end && end != visible {
            continue;
        }
        if !letter.is_space() {
            layout.glyphs.push(glyph(letter, x));
        }
        if letter.letter != '\n' {
            x += letter.advance;
        }
        if !letter.is_space() {
            used = x;
        } else if index < visible {
            x += extra;
        }
    }
    if let Some(dots) = dots {
        layout.glyphs.push(glyph(&dots, used));
        used += dots.advance;
    }
    layout.lines[line as usize].width = used;
}

struct Atlas {
    side: u32,
    coverage: Vec<u8>,
    /// By font, letter, size, and by how much they are thicker.
    glyphs: HashMap<(usize, GlyphId, u16, u8), Option<ImageGlyph>>,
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

    fn glyph(
        &mut self,
        font: &Arc<FontAsset>,
        id: GlyphId,
        size: u16,
        spread: f32,
    ) -> Option<ImageGlyph> {
        let spread = (spread.clamp(0.0, MAX_SPREAD) * SPREAD_STEPS).round() as u8;
        let key = (self.font_index(font), id, size, spread);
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
        let spread = f32::from(spread) / SPREAD_STEPS;
        let margin = spread.ceil() as u32;
        let (inner_width, inner_height) =
            (bounds.width().ceil() as u32, bounds.height().ceil() as u32);
        let (width, height) = (inner_width + 2 * margin, inner_height + 2 * margin);
        let Some([left, top]) = self.allocate(width, height) else {
            self.is_full = true;
            return None;
        };
        let mut drawn = vec![0.0_f32; (width * height) as usize];
        outline.draw(|x, y, coverage| {
            if x < inner_width && y < inner_height {
                let index = (y + margin) * width + x + margin;
                drawn[index as usize] = coverage.clamp(0.0, 1.0);
            }
        });
        if spread > 0.0 {
            drawn = thicker(&drawn, width as usize, spread);
        }
        for (y, row) in drawn.chunks(width.max(1) as usize).enumerate() {
            let start = ((top + y as u32) * self.side + left) as usize;
            for (x, coverage) in row.iter().enumerate() {
                self.coverage[start + x] = (coverage * 255.0).round() as u8;
            }
        }
        self.image = None;
        let glyph = ImageGlyph {
            offset: vec2(bounds.min.x, bounds.min.y) - margin as f32,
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

/// Moves the edges of a shape outwards by `spread` pixels.
fn thicker(shape: &[f32], width: usize, spread: f32) -> Vec<f32> {
    let reach = spread.ceil() as isize;
    let mut offsets = Vec::new();
    for y in -reach..=reach {
        for x in -reach..=reach {
            let distance = ((x * x + y * y) as f32).sqrt();
            // The edge of the circle is smooth.
            let share = (spread + 1.0 - distance).clamp(0.0, 1.0);
            if share > 0.0 {
                offsets.push((x, y, share));
            }
        }
    }
    let height = shape.len().checked_div(width).unwrap_or(0);
    let mut result = shape.to_vec();
    for (index, coverage) in shape.iter().enumerate().filter(|(_, c)| **c > 0.0) {
        let (x, y) = ((index % width) as isize, (index / width) as isize);
        for (offset_x, offset_y, share) in &offsets {
            let (x, y) = (x + offset_x, y + offset_y);
            if x >= 0 && y >= 0 && x < width as isize && y < height as isize {
                let target = &mut result[y as usize * width + x as usize];
                *target = target.max(coverage * share);
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(text: &str) -> TextRequest<'_> {
        TextRequest {
            text,
            rich: true,
            style: FontStyle::Normal,
            size: 20.0,
            line_spacing: 1.0,
            character_spacing: 0.0,
            wrap_width: None,
            justify: false,
            limit: None,
            ellipsis: false,
        }
    }

    fn layout(request: &TextRequest<'_>) -> TextLayout {
        place(&Family::new(&AssetLibrary::default(), 0).unwrap(), request)
    }

    fn lines(text: &str, width: Option<f32>) -> Vec<usize> {
        let layout = layout(&TextRequest {
            wrap_width: width,
            ..request(text)
        });
        assert!(width.is_none_or(|width| layout.size.x <= width + 0.01));
        assert_eq!(layout.carets.len(), text.chars().count() + 1);
        let mut counts = vec![0; layout.lines.len()];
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
        // Ideographs need no spaces.
        assert!(lines("你好世界你好世界", Some(60.0)).len() >= 2);
    }

    #[test]
    fn styles_change_the_size() {
        let width = |text: &str| layout(&request(text)).size.x;
        assert!(width("<b>word</b>") > width("word"));
        assert_eq!(width("<color=red>word</color>"), width("word"));
        let large = layout(&request("a\n<size=200%>b</size>\nc"));
        let heights: Vec<_> = large.lines.iter().map(|l| l.bottom - l.top).collect();
        assert!((heights[1] / heights[0] - 2.0).abs() < 0.01 && heights[0] == heights[2]);
        // Inter has bold letters, but no italic ones.
        let glyph = layout(&request("<b>a</b><i>b</i>")).glyphs;
        assert_eq!(glyph[0].style, GlyphStyle::default());
        assert!(glyph[1].style.make_italic && glyph[0].font != glyph[1].font);
    }

    #[test]
    fn fonts_replace_each_other() {
        let font = |id, name: &str, settings| {
            let assets = AssetLibrary::default();
            let mut font = FontAsset::clone(assets.font(id).unwrap());
            font.settings = settings;
            font.name = name.to_owned();
            Arc::new(font)
        };
        // Without a bold variant, letters are made thicker.
        let family = Family {
            regular: vec![font(INTER, "Plain", Default::default())],
            bold: vec![None],
            italic: vec![None],
        };
        let (chosen, style) = family.choose('a', true, true);
        assert!(chosen.name == "Plain" && style.make_bold && style.make_italic);
        // A letter that no font has is that of the first one.
        assert_eq!(
            family.choose('\u{e123}', true, false).1,
            GlyphStyle::default()
        );
        let family = Family::new(&AssetLibrary::default(), INTER).unwrap();
        let (chosen, style) = family.choose('a', true, false);
        assert!(chosen.id != INTER && !style.make_bold);
    }

    #[test]
    fn long_texts_are_shortened() {
        let text = "one two three four five six";
        let limited = |ellipsis, height| {
            layout(&TextRequest {
                wrap_width: Some(80.0),
                limit: Some(vec2(80.0, height)),
                ellipsis,
                ..request(text)
            })
        };
        let all = limited(false, 1000.0);
        assert!(all.lines.len() > 2);
        let cut = limited(false, all.lines[1].bottom);
        assert_eq!(cut.lines.len(), 2);
        assert!(cut.glyphs.len() < all.glyphs.len());
        let dots = limited(true, all.lines[1].bottom);
        assert!(dots.size.x <= 80.01);
        assert_eq!(dots.carets.len(), text.len() + 1);
        let last = dots.glyphs.last().unwrap();
        assert_eq!(last.id, dots.fonts[last.font as usize].font.glyph_id('…'));
        // A single line that is too long.
        let line = layout(&TextRequest {
            limit: Some(vec2(60.0, 100.0)),
            ellipsis: true,
            ..request(text)
        });
        assert!(line.lines.len() == 1 && line.size.x <= 60.01);
    }

    #[test]
    fn lines_can_be_justified_and_fitted() {
        let text = "one two three four five six";
        let justified = layout(&TextRequest {
            wrap_width: Some(100.0),
            justify: true,
            ..request(text)
        });
        let widths: Vec<_> = justified.lines.iter().map(|line| line.width).collect();
        let (last, others) = widths.split_last().unwrap();
        assert!(others.iter().all(|width| (width - 100.0).abs() < 0.1));
        assert!(*last < 99.0);

        let mut system = TextSystem::default();
        let assets = AssetLibrary::default();
        let mut size = |area: Vec2| {
            let request = TextRequest {
                wrap_width: Some(area.x),
                ..request(text)
            };
            let layout = system.best_fit(&assets, 0, &request, area, [5.0, 60.0]);
            let layout = layout.unwrap();
            assert!(layout.size.cmple(area + 0.1).all() || layout.font_size == 5.0);
            layout.font_size
        };
        assert_eq!(size(vec2(2000.0, 200.0)), 60.0);
        let small = size(vec2(100.0, 50.0));
        assert!((8.0..20.0).contains(&small), "{small}");
        assert_eq!(size(vec2(10.0, 10.0)), 5.0);
    }

    #[test]
    fn places_belong_to_letters() {
        let layout = layout(&request("ab\ncd\n"));
        let carets: Vec<_> = layout.carets.iter().map(|c| c.line).collect();
        assert_eq!(carets, [0, 0, 0, 1, 1, 1, 2]);
        assert!(layout.carets[1].x > 0.0 && layout.carets[2].x > layout.carets[1].x);
        assert_eq!((layout.carets[3].x, layout.carets[6].x), (0.0, 0.0));
        let index = |x: f32, y: f32| layout.index_at(vec2(x, y), |_| 0.0);
        assert_eq!([index(-5.0, -5.0), index(500.0, 5.0)], [0, 2]);
        assert_eq!([index(0.0, 30.0), index(500.0, 30.0)], [3, 5]);
        assert_eq!(index(500.0, 500.0), 6);
    }

    #[test]
    fn letters_become_thicker() {
        let mut atlas = Atlas::default();
        let font = AssetLibrary::default().font(0).unwrap().clone();
        let id = font.font.glyph_id('I');
        let mut ink = |spread| {
            let glyph = atlas.glyph(&font, id, 40, spread).unwrap();
            let rows = glyph.min.y as u32..(glyph.min.y + glyph.size.y) as u32;
            let sum: u32 = rows
                .flat_map(|y| {
                    let start = (y * atlas.side) as usize + glyph.min.x as usize;
                    atlas.coverage[start..start + glyph.size.x as usize].iter()
                })
                .map(|value| u32::from(*value))
                .sum();
            (glyph.size, sum)
        };
        let (thin, thick) = (ink(0.0), ink(2.0));
        assert_eq!(thick.0, thin.0 + 4.0);
        assert!(thick.1 > thin.1 * 3 / 2);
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
        let font = AssetLibrary::default().font(0).unwrap().clone();
        let draw = |system: &mut TextSystem| {
            for size in [200, 201, 202] {
                for letter in 'A'..='Z' {
                    system.glyph(&font, font.font.glyph_id(letter), size, 0.0);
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
