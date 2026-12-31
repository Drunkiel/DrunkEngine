//! The logos that are seen while a game starts. The editor shows a preview of them.

use egui::{
    Align2, Color32, ColorImage, Context, FontId, Painter, Pos2, Rect, TextureHandle,
    TextureOptions, pos2, vec2,
};
use engine_project::sections::{LogoPosition, SplashSettings};
use engine_scene::engine_assets::{Pixels, TextureAsset};
use image::{
    RgbaImage,
    imageops::{self, FilterType},
};

/// For dark backgrounds, and for bright ones.
const ENGINE_LOGOS: [&[u8]; 2] = [
    include_bytes!("../assets/logo_light.png"),
    include_bytes!("../assets/logo_dark.png"),
];

/// Between a logo and the edges, as a part of the height of the window.
const MARGIN: f32 = 0.045;

/// Larger logos are made smaller, also because graphics cards have a limit.
const MAX_SIDE: u32 = 2048;

/// The images of a splash screen.
pub struct Splash {
    /// `None` for the name of the game.
    logo: Option<Logo>,
    engine_logos: [Option<Logo>; 2],
}

/// An image in several sizes, each half as large as the one before. The smallest one that is
/// large enough is shown, because small letters would lose parts otherwise.
struct Logo(Vec<TextureHandle>);

impl Logo {
    const SMALLEST: u32 = 32;

    fn new(ctx: &Context, mut image: RgbaImage) -> Self {
        let mut sizes = vec![upload(ctx, &image)];
        while image.height() / 2 >= Self::SMALLEST && image.width() >= 2 {
            let (width, height) = (image.width() / 2, image.height() / 2);
            image = imageops::resize(&image, width, height, FilterType::Triangle);
            sizes.push(upload(ctx, &image));
        }
        Self(sizes)
    }

    /// `height` is in pixels.
    fn texture(&self, height: f32) -> &TextureHandle {
        let mut sizes = self.0.iter().rev();
        let fitting = sizes.find(|texture| texture.size()[1] as f32 >= height * 0.95);
        fitting.unwrap_or(&self.0[0])
    }
}

impl Splash {
    /// `logo` is the image that the settings refer to.
    pub fn new(ctx: &Context, logo: Option<&TextureAsset>) -> Self {
        let logo = logo.and_then(|logo| {
            let pixels = logo.load(MAX_SIDE);
            let pixels = pixels
                .inspect_err(|error| log::error!("could not load the logo {}: {error}", logo.name));
            let Pixels { size, rgba } = pixels.ok()?;
            Some(Logo::new(ctx, RgbaImage::from_raw(size[0], size[1], rgba)?))
        });
        let engine_logos = ENGINE_LOGOS.map(|data| {
            let image = image::load_from_memory(data)
                .inspect_err(|error| log::error!("could not load the logo of the engine: {error}"));
            Some(Logo::new(ctx, image.ok()?.into_rgba8()))
        });
        Self { logo, engine_logos }
    }

    /// Draws the splash screen. `background` and `logos` are how much is visible, from 0 to 1.
    /// `name` is that of the game.
    pub fn paint(
        &self,
        painter: &Painter,
        rect: Rect,
        settings: &SplashSettings,
        name: &str,
        [background, logos]: [f32; 2],
    ) {
        let painter = painter.with_clip_rect(rect);
        let parts = settings.background.map(|part| part.clamp(0.0, 1.0));
        let [red, green, blue] = parts.map(|part| (part * 255.0).round() as u8);
        let color = Color32::from_rgb(red, green, blue);
        painter.rect_filled(rect, 0.0, color.gamma_multiply(background));

        let brightness = parts[0] * 0.3 + parts[1] * 0.59 + parts[2] * 0.11;
        let is_bright = brightness > 0.5;
        if settings.show_logo {
            let (position, size) = (settings.logo_position, settings.logo_size);
            match &self.logo {
                Some(logo) => paint_logo(&painter, rect, logo, position, size, logos),
                None => paint_name(&painter, rect, name, position, size, is_bright, logos),
            }
        }
        let engine_logo = &self.engine_logos[usize::from(is_bright)];
        if settings.show_engine_logo
            && let Some(logo) = engine_logo
        {
            let (position, size) = (settings.engine_logo_position, settings.engine_logo_size);
            paint_logo(&painter, rect, logo, position, size, logos);
        }
    }
}

fn upload(ctx: &Context, image: &RgbaImage) -> TextureHandle {
    let size = [image.width() as usize, image.height() as usize];
    let image = ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    ctx.load_texture("logo", image, TextureOptions::LINEAR)
}

/// Where something with this size goes.
fn place(rect: Rect, size: egui::Vec2, position: LogoPosition) -> Rect {
    let free = rect.shrink(rect.height() * MARGIN).size() - size;
    let [x, y] = position.fractions();
    let corner = rect.min + vec2(1.0, 1.0) * rect.height() * MARGIN;
    Rect::from_min_size(corner + vec2(free.x * x, free.y * y), size)
}

fn paint_logo(
    painter: &Painter,
    rect: Rect,
    logo: &Logo,
    position: LogoPosition,
    height: f32,
    visible: f32,
) {
    let image = logo.0[0].size_vec2();
    let inside = rect.shrink(rect.height() * MARGIN);
    // Wide logos must still fit into narrow windows.
    let height = (rect.height() * height).min(inside.width() * image.y / image.x.max(1.0));
    let size = vec2(height * image.x / image.y.max(1.0), height);
    let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    let tint = Color32::WHITE.gamma_multiply(visible);
    let texture = logo.texture(height * painter.pixels_per_point());
    painter.image(texture.id(), place(rect, size, position), whole, tint);
}

fn paint_name(
    painter: &Painter,
    rect: Rect,
    name: &str,
    position: LogoPosition,
    height: f32,
    is_bright: bool,
    visible: f32,
) {
    let color = if is_bright {
        Color32::from_gray(25)
    } else {
        Color32::from_gray(245)
    };
    let color = color.gamma_multiply(visible);
    // A line of text looks much larger than an image with the same height.
    let size = (rect.height() * height * 0.3).max(1.0);
    let text = |size| painter.layout_no_wrap(name.to_owned(), FontId::proportional(size), color);
    let width = text(size).size().x.max(1.0);
    let inside = rect.shrink(rect.height() * MARGIN).width();
    let galley = text(size * (inside / width).min(1.0));
    let place = place(rect, galley.size(), position);
    painter.galley(Align2::LEFT_TOP.pos_in_rect(&place), galley, color);
}

/// How much of a splash screen is visible after some seconds: the background and the logos.
/// `None` once it is over. This is the preview; a game stays longer until it is loaded.
pub fn visibility(settings: &SplashSettings, time: f32) -> Option<[f32; 2]> {
    let (fade, duration) = (settings.fade.max(0.0), settings.duration.max(0.0));
    let part = |time: f32| {
        if fade > 0.0 {
            (time / fade).clamp(0.0, 1.0)
        } else {
            1.0
        }
    };
    if time < fade + duration {
        Some([1.0, part(time)])
    } else {
        let rest = 2.0 * fade + duration - time;
        (rest > 0.0).then(|| [part(rest); 2])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splash_screens_appear_and_disappear() {
        let settings = SplashSettings {
            duration: 2.0,
            fade: 0.5,
            ..Default::default()
        };
        let at = |time| visibility(&settings, time);
        assert_eq!(at(0.0), Some([1.0, 0.0]));
        assert_eq!(at(0.25), Some([1.0, 0.5]));
        assert_eq!(at(2.4), Some([1.0, 1.0]));
        assert_eq!(at(2.75), Some([0.5, 0.5]));
        assert_eq!(at(3.0), None);
    }

    #[test]
    fn logos_stay_inside() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(1600.0, 1000.0));
        let size = vec2(200.0, 100.0);
        for position in LogoPosition::ALL {
            assert!(rect.contains_rect(place(rect, size, position)));
        }
        let center = place(rect, size, LogoPosition::Center).center();
        assert!((center - rect.center()).length() < 0.01);
        let corner = place(rect, size, LogoPosition::BottomRight).max;
        assert!((corner - (rect.max - vec2(45.0, 45.0))).length() < 0.01);
    }
}
