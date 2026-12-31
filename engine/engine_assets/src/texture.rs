use std::{
    io::{BufReader, Cursor},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use engine_project::storage;
use image::{DynamicImage, ImageFormat, ImageReader, RgbaImage, imageops::FilterType};
use serde::{Deserialize, Serialize};

use crate::{AssetId, builtin};

/// How a texture is drawn larger or smaller than it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Filter {
    /// Keeps pixels sharp, for pixel art.
    Point,
    #[default]
    Bilinear,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpriteMode {
    /// The whole image is one sprite.
    #[default]
    Single,
    /// The image contains several sprites, made in the Sprite Editor.
    Multiple,
}

/// A part of an image in pixels. `y` counts from the top.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpriteRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl SpriteRect {
    pub const fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(&self) -> u32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> u32 {
        self.y + self.height
    }

    /// The part that is inside of an image, at least one pixel large.
    pub fn clamped(self, [width, height]: [u32; 2]) -> Self {
        let x = self.x.min(width.saturating_sub(1));
        let y = self.y.min(height.saturating_sub(1));
        Self {
            x,
            y,
            width: self.width.clamp(1, (width - x).max(1)),
            height: self.height.clamp(1, (height - y).max(1)),
        }
    }

    pub fn touches(&self, other: &Self) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    pub fn union(&self, other: &Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Self {
            x,
            y,
            width: self.right().max(other.right()) - x,
            height: self.bottom().max(other.bottom()) - y,
        }
    }

    pub fn area(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }

    /// The number of pixels in both.
    pub fn common_area(&self, other: &Self) -> u64 {
        let length = |a: [u32; 2], b: [u32; 2]| a[1].min(b[1]).saturating_sub(a[0].max(b[0]));
        u64::from(length([self.x, self.right()], [other.x, other.right()]))
            * u64::from(length([self.y, self.bottom()], [other.y, other.bottom()]))
    }
}

/// Widths in pixels of the sides that are not stretched when a sprite is sliced.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Border {
    pub left: u32,
    pub right: u32,
    pub top: u32,
    pub bottom: u32,
}

impl Border {
    pub const fn all(width: u32) -> Self {
        Self {
            left: width,
            right: width,
            top: width,
            bottom: width,
        }
    }
}

/// A sprite in an image with several of them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpriteData {
    /// Unique within the image, and never changed, because scenes refer to it.
    pub id: u32,
    pub name: String,
    pub rect: SpriteRect,
    #[serde(default = "center")]
    pub pivot: [f32; 2],
    #[serde(default)]
    pub border: Border,
}

fn center() -> [f32; 2] {
    [0.5, 0.5]
}

/// How an image is imported.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextureSettings {
    /// How many pixels are as long as one unit of the world.
    pub pixels_per_unit: f32,
    pub filter: Filter,
    pub sprite_mode: SpriteMode,
    /// The point of the image that is at the position of an object, from (0, 0) in the
    /// bottom left corner to (1, 1). Only for a single sprite.
    pub pivot: [f32; 2],
    /// Only for a single sprite.
    pub border: Border,
    /// Used only for several sprites, but kept if the mode changes.
    pub sprites: Vec<SpriteData>,
}

impl Default for TextureSettings {
    fn default() -> Self {
        Self {
            pixels_per_unit: 100.0,
            filter: Filter::default(),
            sprite_mode: SpriteMode::default(),
            pivot: center(),
            border: Border::default(),
            sprites: Vec::new(),
        }
    }
}

impl TextureSettings {
    /// An id that no sprite has yet.
    pub fn unused_sprite_id(&self) -> u32 {
        self.sprites.iter().map(|s| s.id).max().unwrap_or(0) + 1
    }
}

/// The number of the sprite that is all of an image.
pub const WHOLE_TEXTURE: u32 = 0;

#[derive(Clone, Debug)]
enum Source {
    File(PathBuf),
    /// Inside of a model.
    Embedded(Arc<[u8]>),
    /// Drawn by the engine.
    Builtin,
}

/// An image of the project. It never changes: when the file or the settings do, the
/// library makes a new one.
#[derive(Debug)]
pub struct TextureAsset {
    pub id: AssetId,
    /// Different for every texture that was ever made. For caches.
    pub version: u64,
    /// The file name without its extension.
    pub name: String,
    /// In pixels.
    pub size: [u32; 2],
    pub settings: TextureSettings,
    source: Source,
}

/// The decoded contents of an image.
pub struct Pixels {
    pub size: [u32; 2],
    /// Four bytes per pixel, rows from the top, with straight alpha.
    pub rgba: Vec<u8>,
}

/// Colors for calculations with light.
pub struct LinearPixels {
    pub size: [u32; 2],
    /// Red, green and blue, rows from the top.
    pub colors: Vec<[f32; 3]>,
}

fn to_linear(value: f32) -> f32 {
    if value <= 0.040_45 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn memory_reader(bytes: &[u8]) -> Result<ImageReader<Cursor<&[u8]>>, String> {
    ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| error.to_string())
}

fn read_size<R: std::io::BufRead + std::io::Seek>(
    reader: ImageReader<R>,
) -> Result<[u32; 2], String> {
    let (width, height) = reader
        .into_dimensions()
        .map_err(|error| error.to_string())?;
    if width == 0 || height == 0 {
        return Err("the image is empty".to_owned());
    }
    Ok([width, height])
}

impl Pixels {
    pub fn alpha(&self, x: u32, y: u32) -> u8 {
        let index = (y as usize * self.size[0] as usize + x as usize) * 4 + 3;
        self.rgba.get(index).copied().unwrap_or(0)
    }
}

impl TextureAsset {
    /// Reads only the size of the image.
    pub fn from_file(
        id: AssetId,
        path: PathBuf,
        settings: TextureSettings,
    ) -> Result<Self, String> {
        let file = storage::open(&path).map_err(|error| error.to_string())?;
        let reader = ImageReader::new(BufReader::new(file));
        let mut reader = reader
            .with_guessed_format()
            .map_err(|error| error.to_string())?;
        // The contents of TGA files do not tell what they are.
        if reader.format().is_none()
            && let Ok(format) = ImageFormat::from_path(&path)
        {
            reader.set_format(format);
        }
        let size = read_size(reader)?;
        let name = path
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(Self::new(id, name, size, settings, Source::File(path)))
    }

    /// An image inside of a model. It has no id of its own.
    pub(crate) fn embedded(name: String, bytes: Vec<u8>) -> Result<Self, String> {
        let size = read_size(memory_reader(&bytes)?)?;
        let source = Source::Embedded(bytes.into());
        Ok(Self::new(0, name, size, TextureSettings::default(), source))
    }

    pub(crate) fn builtin(
        id: AssetId,
        name: &str,
        size: [u32; 2],
        settings: TextureSettings,
    ) -> Self {
        Self::new(id, name.to_owned(), size, settings, Source::Builtin)
    }

    fn new(
        id: AssetId,
        name: String,
        size: [u32; 2],
        settings: TextureSettings,
        source: Source,
    ) -> Self {
        static NEXT_VERSION: AtomicU64 = AtomicU64::new(1);
        Self {
            id,
            version: NEXT_VERSION.fetch_add(1, Ordering::Relaxed),
            name,
            size,
            settings,
            source,
        }
    }

    /// `None` for images of the engine and in models.
    pub fn path(&self) -> Option<&PathBuf> {
        match &self.source {
            Source::File(path) => Some(path),
            Source::Embedded(_) | Source::Builtin => None,
        }
    }

    /// Whether colors in the image can be brighter than white, as in pictures of the sky.
    pub fn is_hdr(&self) -> bool {
        self.path().is_some_and(|path| {
            ImageFormat::from_path(path).is_ok_and(|format| format == ImageFormat::Hdr)
        })
    }

    /// The decoded image, or `None` for images of the engine.
    fn decode(&self) -> Result<Option<DynamicImage>, String> {
        let bytes;
        let data: &[u8] = match &self.source {
            Source::File(path) => {
                bytes = storage::read(path).map_err(|error| error.to_string())?;
                &bytes
            }
            Source::Embedded(bytes) => bytes,
            Source::Builtin => return Ok(None),
        };
        let mut reader = memory_reader(data)?;
        // The contents of TGA files do not tell what they are.
        if let (None, Some(path)) = (reader.format(), self.path())
            && let Ok(format) = ImageFormat::from_path(path)
        {
            reader.set_format(format);
        }
        let image = reader.decode().map_err(|error| error.to_string())?;
        Ok(Some(image))
    }

    /// Decodes the image to linear colors without a limit, made smaller like in
    /// [`load`](Self::load).
    pub fn load_linear(&self, max_side: u32) -> Result<LinearPixels, String> {
        let image = self.decode()?.ok_or("the engine has no such image")?;
        let is_hdr = matches!(
            image,
            DynamicImage::ImageRgb32F(_) | DynamicImage::ImageRgba32F(_)
        );
        let longest = image.width().max(image.height());
        let image = if longest > max_side {
            image.resize(max_side, max_side, FilterType::Triangle)
        } else {
            image
        };
        let image = image.into_rgb32f();
        let size = [image.width(), image.height()];
        let mut colors = image.into_raw();
        if !is_hdr {
            for value in &mut colors {
                *value = to_linear(*value);
            }
        }
        Ok(LinearPixels {
            size,
            colors: colors.as_chunks().0.to_vec(),
        })
    }

    /// Decodes the image. It becomes smaller if one of its sides is longer than
    /// `max_side`.
    pub fn load(&self, max_side: u32) -> Result<Pixels, String> {
        let Some(image) = self.decode()? else {
            return Ok(builtin::draw(self.id, self.size));
        };
        let longest = image.width().max(image.height());
        let image: RgbaImage = if longest > max_side {
            image
                .resize(max_side, max_side, FilterType::Triangle)
                .into_rgba8()
        } else {
            image.into_rgba8()
        };
        Ok(Pixels {
            size: [image.width(), image.height()],
            rgba: image.into_raw(),
        })
    }

    /// The sprite with this id. Images with a single sprite have the same one for all
    /// ids, so that references survive a change of the mode.
    pub fn sprite(&self, id: u32) -> Option<SpriteView<'_>> {
        let settings = &self.settings;
        let (name, rect, pivot, border) = match settings.sprite_mode {
            SpriteMode::Single => (
                &self.name,
                SpriteRect::new(0, 0, self.size[0], self.size[1]),
                settings.pivot,
                settings.border,
            ),
            SpriteMode::Multiple => {
                let sprite = settings.sprites.iter().find(|sprite| sprite.id == id)?;
                // The image can have become smaller.
                let rect = sprite.rect.clamped(self.size);
                (&sprite.name, rect, sprite.pivot, sprite.border)
            }
        };
        Some(SpriteView {
            name,
            rect,
            pivot,
            border,
            pixels_per_unit: settings.pixels_per_unit.max(0.001),
            texture_size: self.size,
        })
    }

    /// The ids of all sprites in the image.
    pub fn sprite_ids(&self) -> Vec<u32> {
        match self.settings.sprite_mode {
            SpriteMode::Single => vec![WHOLE_TEXTURE],
            SpriteMode::Multiple => self.settings.sprites.iter().map(|s| s.id).collect(),
        }
    }
}

/// Everything needed to draw a sprite.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpriteView<'a> {
    pub name: &'a str,
    pub rect: SpriteRect,
    pub pivot: [f32; 2],
    pub border: Border,
    pub pixels_per_unit: f32,
    pub texture_size: [u32; 2],
}

impl SpriteView<'_> {
    /// In units of the world.
    pub fn size(&self) -> [f32; 2] {
        [self.rect.width, self.rect.height].map(|side| side as f32 / self.pixels_per_unit)
    }

    /// The corners in the texture, from (0, 0) at the top left to (1, 1): left, top,
    /// right, bottom.
    pub fn uv(&self) -> [f32; 4] {
        let [width, height] = self.texture_size.map(|side| side as f32);
        [
            self.rect.x as f32 / width,
            self.rect.y as f32 / height,
            self.rect.right() as f32 / width,
            self.rect.bottom() as f32 / height,
        ]
    }
}
