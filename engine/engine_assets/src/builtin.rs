//! Sprites that exist in every project: simple shapes, and parts of controls.

use crate::{
    AssetId, Border, Filter, Pixels, SpriteData, SpriteMode, SpriteRect, TextureAsset,
    TextureSettings,
};

/// The image with shapes for 2D games. They are one unit high.
pub const SHAPES: AssetId = 1;
/// The image with parts of the user interface.
pub const UI_SPRITES: AssetId = 2;

const SHAPE_SIDE: u32 = 128;
const UI_SIDE: u32 = 32;
/// Empty pixels between sprites, so that they do not run into each other.
const GAP: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinSprite {
    Square,
    Circle,
    Capsule,
    Triangle,
    Hexagon,
    /// A rectangle with round corners, to be sliced.
    Panel,
    Knob,
    Checkmark,
}

impl BuiltinSprite {
    pub const ALL_SHAPES: [Self; 5] = [
        Self::Square,
        Self::Circle,
        Self::Capsule,
        Self::Triangle,
        Self::Hexagon,
    ];
    const ALL_UI: [Self; 3] = [Self::Panel, Self::Knob, Self::Checkmark];

    pub fn name(self) -> &'static str {
        match self {
            Self::Square => "Square",
            Self::Circle => "Circle",
            Self::Capsule => "Capsule",
            Self::Triangle => "Triangle",
            Self::Hexagon => "Hexagon",
            Self::Panel => "Panel",
            Self::Knob => "Knob",
            Self::Checkmark => "Checkmark",
        }
    }

    pub fn texture(self) -> AssetId {
        match self {
            Self::Panel | Self::Knob | Self::Checkmark => UI_SPRITES,
            _ => SHAPES,
        }
    }

    /// The id within its image.
    pub fn sprite(self) -> u32 {
        let position = |sprites: &[Self]| sprites.iter().position(|s| *s == self);
        let index = position(&Self::ALL_SHAPES).or_else(|| position(&Self::ALL_UI));
        index.unwrap_or(0) as u32 + 1
    }

    /// How much of a pixel is covered. `x` and `y` go from -1 to 1 with `y` up, and
    /// `pixel` is the size of a pixel in this scale.
    fn coverage(self, x: f32, y: f32, pixel: f32) -> f32 {
        // Distance to the outline, negative inside.
        let distance = match self {
            Self::Square => -1.0,
            Self::Circle | Self::Knob => x.hypot(y) - 1.0,
            // Half as wide as high.
            Self::Capsule => x.hypot((y.abs() - 0.5).max(0.0)) - 0.5,
            Self::Triangle => {
                // An isosceles triangle that fills the square.
                let side = (x.abs() * 2.0 + y - 1.0) / 5_f32.sqrt();
                side.max(-1.0 - y)
            }
            Self::Hexagon => {
                let slope = 3_f32.sqrt() / 2.0;
                y.abs().max(y.abs() * 0.5 + x.abs() * slope) / slope - 1.0
            }
            Self::Panel => {
                const RADIUS: f32 = 0.5;
                let corner = |v: f32| (v.abs() - 1.0 + RADIUS).max(0.0);
                corner(x).hypot(corner(y)) - RADIUS
            }
            Self::Checkmark => {
                let corner = (-0.2, -0.5);
                let line = |end: (f32, f32)| {
                    let (dx, dy) = (end.0 - corner.0, end.1 - corner.1);
                    let along = ((x - corner.0) * dx + (y - corner.1) * dy) / (dx * dx + dy * dy);
                    let along = along.clamp(0.0, 1.0);
                    (x - corner.0 - dx * along).hypot(y - corner.1 - dy * along)
                };
                line((-0.7, 0.0)).min(line((0.75, 0.6))) - 0.16
            }
        };
        (0.5 - distance / pixel).clamp(0.0, 1.0)
    }
}

fn cell(id: AssetId) -> (&'static [BuiltinSprite], u32) {
    if id == UI_SPRITES {
        (&BuiltinSprite::ALL_UI, UI_SIDE)
    } else {
        (&BuiltinSprite::ALL_SHAPES, SHAPE_SIDE)
    }
}

pub(crate) fn textures() -> [TextureAsset; 2] {
    [(SHAPES, "Shapes"), (UI_SPRITES, "UI")].map(|(id, name)| {
        let (sprites, side) = cell(id);
        let data = (0..).zip(sprites).map(|(index, sprite)| {
            let x = index * (side + GAP);
            SpriteData {
                id: sprite.sprite(),
                name: sprite.name().to_owned(),
                rect: match sprite {
                    BuiltinSprite::Capsule => SpriteRect::new(x + side / 4, 0, side / 2, side),
                    _ => SpriteRect::new(x, 0, side, side),
                },
                pivot: [0.5, 0.5],
                border: match sprite {
                    BuiltinSprite::Panel => Border::all(10),
                    _ => Border::default(),
                },
            }
        });
        let settings = TextureSettings {
            pixels_per_unit: if id == SHAPES { side as f32 } else { 100.0 },
            filter: Filter::Bilinear,
            sprite_mode: SpriteMode::Multiple,
            sprites: data.collect(),
            ..Default::default()
        };
        let width = sprites.len() as u32 * (side + GAP);
        TextureAsset::builtin(id, name, [width, side], settings)
    })
}

pub(crate) fn draw(id: AssetId, size: [u32; 2]) -> Pixels {
    let (sprites, side) = cell(id);
    let pixel = 2.0 / side as f32;
    let center = |index: u32| (index as f32 + 0.5) * pixel - 1.0;
    let mut rgba = Vec::with_capacity(size[0] as usize * size[1] as usize * 4);
    for row in 0..size[1] {
        for column in 0..size[0] {
            let sprite = sprites.get((column / (side + GAP)) as usize);
            let x = column % (side + GAP);
            let coverage = match sprite {
                Some(sprite) if x < side => sprite.coverage(center(x), -center(row), pixel),
                _ => 0.0,
            };
            rgba.extend([255, 255, 255, (coverage * 255.0).round() as u8]);
        }
    }
    Pixels { size, rgba }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprites_are_where_their_images_have_them() {
        for texture in textures() {
            let pixels = texture.load(u32::MAX).unwrap();
            assert_eq!(
                pixels.rgba.len(),
                (texture.size[0] * texture.size[1] * 4) as usize
            );
            for sprite in &texture.settings.sprites {
                let rect = sprite.rect;
                assert!(rect.right() <= texture.size[0], "{}", sprite.name);
                if sprite.name != "Checkmark" {
                    let center = pixels.alpha(rect.x + rect.width / 2, rect.height / 2);
                    assert_eq!(center, 255, "{}", sprite.name);
                }
                // Only the square has something in this corner.
                let corner = pixels.alpha(rect.x, 0);
                assert_eq!(corner == 255, sprite.name == "Square", "{}", sprite.name);
            }
        }
        let sprite = BuiltinSprite::Knob;
        let texture = &textures()[1];
        assert_eq!(texture.id, sprite.texture());
        assert_eq!(texture.sprite(sprite.sprite()).unwrap().name, "Knob");
    }
}
