//! The light that comes from the sky, and what shiny surfaces reflect.

use std::{f32::consts::PI, sync::Arc};

use engine_assets::TextureAsset;
use glam::{Quat, Vec2, Vec3, vec2, vec3};

/// Everything about the surroundings that matters for a picture. Colors are linear.
#[derive(Clone, Debug)]
pub struct SkyView {
    pub panorama: Option<Arc<TextureAsset>>,
    /// Turns the panorama around the Y axis, in radians.
    pub rotation: f32,
    /// Above, at the horizon and below, without a panorama.
    pub colors: [Vec3; 3],
    pub brightness: f32,
    pub ambient_intensity: f32,
    pub reflection_intensity: f32,
}

impl PartialEq for SkyView {
    fn eq(&self, other: &Self) -> bool {
        let version = |sky: &Self| sky.panorama.as_ref().map(|image| image.version);
        let numbers = |sky: &Self| {
            (
                sky.rotation,
                sky.colors,
                sky.brightness,
                sky.ambient_intensity,
                sky.reflection_intensity,
            )
        };
        version(self) == version(other) && numbers(self) == numbers(other)
    }
}

impl SkyView {
    /// The weak light in scenes without a sky, so that shadows are not black.
    pub fn none() -> Self {
        let ambient = vec3(0.09, 0.1, 0.12);
        Self {
            panorama: None,
            rotation: 0.0,
            colors: [ambient * 1.2, ambient, ambient * 0.8],
            brightness: 1.0,
            ambient_intensity: 1.0,
            reflection_intensity: 1.0,
        }
    }

    /// The color in a direction, without a panorama. The shader has the same function.
    fn gradient(&self, direction: Vec3) -> Vec3 {
        let [top, horizon, ground] = self.colors;
        let up = direction.y;
        if up >= 0.0 {
            horizon.lerp(top, up.sqrt())
        } else {
            horizon.lerp(ground, (-up * 6.0).min(1.0).sqrt())
        }
    }
}

/// The place of a direction in a panorama, from (0, 0) at the top left. The shader has the
/// same function.
fn panorama_uv(direction: Vec3) -> Vec2 {
    vec2(
        direction.x.atan2(direction.z) / (2.0 * PI) + 0.5,
        direction.y.clamp(-1.0, 1.0).acos() / PI,
    )
}

fn panorama_direction(uv: Vec2) -> Vec3 {
    let (sin_x, cos_x) = ((uv.x - 0.5) * 2.0 * PI).sin_cos();
    let (sin_y, cos_y) = (uv.y * PI).sin_cos();
    vec3(sin_x * sin_y, cos_y, cos_x * sin_y)
}

/// A picture of all directions.
#[derive(Clone, Debug)]
pub struct Panorama {
    pub size: [u32; 2],
    pub colors: Vec<Vec3>,
}

impl Panorama {
    /// The same color in all directions.
    pub fn single(color: Vec3) -> Self {
        Self {
            size: [1, 1],
            colors: vec![color],
        }
    }

    fn new(size: [u32; 2], color: impl Fn(Vec3) -> Vec3) -> Self {
        let [width, height] = size.map(|side| side as f32);
        let colors = (0..size[1]).flat_map(|y| {
            let color = &color;
            (0..size[0]).map(move |x| {
                let uv = vec2((x as f32 + 0.5) / width, (y as f32 + 0.5) / height);
                color(panorama_direction(uv))
            })
        });
        Self {
            size,
            colors: colors.collect(),
        }
    }

    /// The color between the four closest pixels.
    fn sample(&self, direction: Vec3) -> Vec3 {
        let [width, height] = self.size.map(|side| side as i32);
        let place = panorama_uv(direction) * vec2(width as f32, height as f32) - 0.5;
        let part = place - place.floor();
        let (x, y) = (place.x.floor() as i32, place.y.floor() as i32);
        let pixel = |x: i32, y: i32| {
            let index = y.clamp(0, height - 1) * width + x.rem_euclid(width);
            self.colors[index as usize]
        };
        let top = pixel(x, y).lerp(pixel(x + 1, y), part.x);
        let bottom = pixel(x, y + 1).lerp(pixel(x + 1, y + 1), part.x);
        top.lerp(bottom, part.y)
    }

    /// Half as large. Pixels near the poles are smaller, but this is not noticeable.
    fn halved(&self) -> Self {
        let size = self.size.map(|side| (side / 2).max(1));
        let colors = (0..size[1]).flat_map(|y| {
            (0..size[0]).map(move |x| {
                let pixel = |dx: u32, dy: u32| {
                    let x = (x * 2 + dx).min(self.size[0] - 1);
                    let y = (y * 2 + dy).min(self.size[1] - 1);
                    self.colors[(y * self.size[0] + x) as usize]
                };
                (pixel(0, 0) + pixel(1, 0) + pixel(0, 1) + pixel(1, 1)) * 0.25
            })
        });
        Self {
            size,
            colors: colors.collect(),
        }
    }
}

/// The number of pictures in [`Environment::reflections`].
pub const REFLECTION_LEVELS: usize = 6;

/// What surfaces reflect, calculated from a [`SkyView`].
pub struct Environment {
    /// From smooth to rough surfaces. Each is half as large as the one before.
    pub reflections: Vec<Panorama>,
    /// Light from all sides as spherical harmonics: multiply each with its function of
    /// the normal and add them up. The shader has these functions.
    pub irradiance: [Vec3; 9],
}

impl Environment {
    /// `panorama` is the image of the sky if it has one.
    pub fn new(sky: &SkyView, panorama: Option<&Panorama>) -> Self {
        // Gradients have no details, so a small picture is enough. It has to be fast,
        // because it is calculated again for every change of a color.
        let base = match panorama {
            Some(image) => {
                let mut image = image.clone();
                while image.size[0] >= 512 {
                    image = image.halved();
                }
                Panorama::new([256, 128], |direction| image.sample(direction))
            }
            None => Panorama::new([128, 64], |direction| sky.gradient(direction)),
        };
        let mut sources = vec![base];
        for level in 1..REFLECTION_LEVELS {
            sources.push(sources[level - 1].halved());
        }
        let irradiance = irradiance(&sources[2]);
        let mut reflections = Vec::with_capacity(REFLECTION_LEVELS);
        for level in 0..REFLECTION_LEVELS {
            let roughness = level as f32 / (REFLECTION_LEVELS - 1) as f32;
            reflections.push(if level == 0 {
                sources[0].clone()
            } else {
                blurred(&sources, sources[level].size, roughness)
            });
        }
        Self {
            reflections,
            irradiance,
        }
    }
}

/// What a surface with this roughness reflects when it is seen from the front.
fn blurred(sources: &[Panorama], size: [u32; 2], roughness: f32) -> Panorama {
    const SAMPLES: u32 = 64;
    let alpha = roughness * roughness;
    // Directions around Z, more of them where the surface reflects more.
    let samples: Vec<(Vec3, f32, usize)> = (0..SAMPLES)
        .filter_map(|i| {
            let (u, v) = ((i as f32 + 0.5) / SAMPLES as f32, van_der_corput(i));
            let cos = ((1.0 - v) / (1.0 + (alpha * alpha - 1.0) * v)).sqrt();
            let sin = (1.0 - cos * cos).max(0.0).sqrt();
            let (y, x) = (u * 2.0 * PI).sin_cos();
            let half = vec3(x * sin, y * sin, cos);
            let light = half * (2.0 * half.z) - Vec3::Z;
            // Directions that are far apart use smaller pictures, against noise.
            let density = alpha * alpha / (cos * cos * (alpha * alpha - 1.0) + 1.0).powi(2);
            let area = 4.0 / (SAMPLES as f32 * density.max(1e-4));
            let pixels = area * (sources[0].size[0] * sources[0].size[1]) as f32 / (4.0 * PI);
            let level = (0.5 * pixels.max(1.0).log2() + 0.5) as usize;
            (light.z > 0.0).then_some((light, light.z, level.min(sources.len() - 1)))
        })
        .collect();
    let weight: f32 = samples.iter().map(|(_, weight, _)| weight).sum();
    Panorama::new(size, |direction| {
        let rotation = Quat::from_rotation_arc(Vec3::Z, direction);
        let sum: Vec3 = samples
            .iter()
            .map(|(light, weight, level)| sources[*level].sample(rotation * *light) * *weight)
            .sum();
        sum / weight
    })
}

/// Turns the bits of a number around, which spreads numbers evenly from 0 to 1.
fn van_der_corput(i: u32) -> f32 {
    i.reverse_bits() as f32 / 2.0_f32.powi(32)
}

/// The light on a white surface for every direction of its normal.
fn irradiance(image: &Panorama) -> [Vec3; 9] {
    let mut result = [Vec3::ZERO; 9];
    let mut total = 0.0;
    let [width, height] = image.size;
    for (index, color) in (0..).zip(&image.colors) {
        let (x, y): (u32, u32) = (index % width, index / width);
        let uv = vec2(
            (x as f32 + 0.5) / width as f32,
            (y as f32 + 0.5) / height as f32,
        );
        let area = (uv.y * PI).sin();
        total += area;
        for (sum, value) in result.iter_mut().zip(harmonics(panorama_direction(uv))) {
            *sum += *color * value * area;
        }
    }
    // A surface receives light from half of all directions, less from the side. In the
    // convention of the engine a white surface below a white sky is white.
    let factors = [1.0, 2.0 / 3.0, 0.25];
    for (index, value) in result.iter_mut().enumerate() {
        let band = match index {
            0 => 0,
            1..4 => 1,
            _ => 2,
        };
        *value *= factors[band] * 4.0 * PI / total;
    }
    result
}

/// Functions on a sphere that can be added up to any soft pattern of light.
fn harmonics(d: Vec3) -> [f32; 9] {
    [
        0.282_095,
        0.488_603 * d.y,
        0.488_603 * d.z,
        0.488_603 * d.x,
        1.092_548 * d.x * d.y,
        1.092_548 * d.y * d.z,
        0.315_392 * (3.0 * d.z * d.z - 1.0),
        1.092_548 * d.x * d.z,
        0.546_274 * (d.x * d.x - d.y * d.y),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(environment: &Environment, normal: Vec3) -> Vec3 {
        let parts = environment.irradiance.iter().zip(harmonics(normal));
        parts.map(|(color, value)| *color * value).sum()
    }

    #[test]
    fn an_even_sky_lights_everything_evenly() {
        let sky = SkyView {
            colors: [vec3(1.0, 0.5, 0.25); 3],
            ..SkyView::none()
        };
        let environment = Environment::new(&sky, None);
        for normal in [Vec3::X, Vec3::Y, Vec3::NEG_Z, vec3(0.6, 0.0, 0.8)] {
            let light = light(&environment, normal);
            assert!(light.abs_diff_eq(sky.colors[0], 0.01), "{light}");
        }
        for picture in &environment.reflections {
            for color in &picture.colors {
                assert!(color.abs_diff_eq(sky.colors[0], 0.001), "{color}");
            }
        }
    }

    #[test]
    fn rough_surfaces_reflect_less_detail() {
        // Bright only in front, along Z.
        let image = Panorama::new([64, 32], |d| if d.z > 0.9 { Vec3::ONE } else { Vec3::ZERO });
        let environment = Environment::new(&SkyView::none(), Some(&image));
        let front: Vec<f32> = environment
            .reflections
            .iter()
            .map(|picture| picture.sample(Vec3::Z).x)
            .collect();
        assert!(front.is_sorted_by(|a, b| a >= b), "{front:?}");
        assert!(front[0] > 0.95 && front[5] < 0.7, "{front:?}");
        assert!(light(&environment, Vec3::Z).x > 4.0 * light(&environment, Vec3::NEG_Z).x);
    }

    #[test]
    fn directions_have_a_place_in_the_image() {
        assert_eq!(panorama_uv(Vec3::Z), vec2(0.5, 0.5));
        assert_eq!(panorama_uv(Vec3::Y).y, 0.0);
        for direction in [vec3(0.6, 0.0, 0.8), vec3(-0.48, 0.6, -0.64)] {
            let result = panorama_direction(panorama_uv(direction));
            assert!(result.abs_diff_eq(direction, 1e-5), "{result}");
        }
    }
}
