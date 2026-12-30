//! What a view of a scene looks like, as plain data for the renderer.

use std::{collections::HashMap, sync::Arc};

use bevy_ecs::{entity::Entity, hierarchy::ChildOf, world::World};
use bytemuck::{Pod, Zeroable};
use engine_assets::{
    AssetLibrary, MaterialAsset, TextureAsset,
    mesh::{MeshAsset, Sphere},
    model::mesh_sphere,
};
use glam::{Mat4, Vec2, Vec3, Vec4};

use crate::{
    Scene,
    assets::{Assets, MaterialReference, MeshReference, find_material},
    components::{
        Camera, CameraBackground, Color, DirectionalLight, MeshRenderer, PointLight, ShadowQuality,
        SkinnedMeshRenderer, Sky, SpotLight, Transform,
    },
    meshes::RendererView,
    sky::SkyView,
    sprites::{ScreenCanvases, SpriteCollector, SpriteGeometry, SpriteRenderer},
    ui::Canvas,
};

/// Everything needed to draw one picture.
#[derive(Clone, Debug)]
pub struct RenderView {
    /// From world space to the space of the camera.
    pub view: Mat4,
    /// To clip space with depth from 0 to 1.
    pub projection: Mat4,
    pub background: Color,
    /// Shows the sky instead of the background, if there is one.
    pub show_sky: bool,
    pub contents: SceneContents,
    /// Pairs of points, each pair being one line.
    pub lines: Vec<LineVertex>,
    /// This many of the points at the start of `lines` belong to lines behind sprites.
    pub background_lines: usize,
}

/// A part of a mesh with one material.
#[derive(Clone, Copy, Debug)]
pub struct MeshInstance {
    /// Its position in [`SceneContents::meshes`].
    pub mesh: u32,
    pub sub_mesh: u32,
    /// Its position in [`SceneContents::materials`].
    pub material: u32,
    pub transform: Mat4,
    pub color: Color,
    /// Around the mesh in the world.
    pub sphere: Sphere,
    /// The position of its first bone in [`SceneContents::bones`], if it has any.
    pub first_bone: Option<u32>,
    pub cast_shadows: bool,
    pub receive_shadows: bool,
}

/// A material with its images.
#[derive(Clone, Debug)]
pub struct RenderMaterial {
    pub material: Arc<MaterialAsset>,
    /// In the order of [`MaterialData::maps`](engine_assets::MaterialData::maps).
    pub textures: [Option<Arc<TextureAsset>>; 6],
}

impl RenderMaterial {
    pub fn new(material: Arc<MaterialAsset>, assets: &AssetLibrary) -> Self {
        let textures = material.data.maps().map(|map| {
            let texture = (!map.is_none()).then(|| assets.material_texture(map));
            texture.flatten().cloned()
        });
        Self { material, textures }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct LineVertex {
    pub position: Vec3,
    /// sRGB color and opacity.
    pub color: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LightKind {
    Directional,
    Point {
        range: f32,
    },
    Spot {
        range: f32,
        /// Cosines of half of the angles where the light ends and where it has its full
        /// strength.
        outer: f32,
        inner: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderLight {
    pub kind: LightKind,
    pub position: Vec3,
    /// Direction the light travels in.
    pub direction: Vec3,
    /// Linear color multiplied by the intensity.
    pub color: Vec3,
}

/// The shadows of the first light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadows {
    pub strength: f32,
    pub quality: ShadowQuality,
}

/// The part of the world that a view shows.
pub struct Frustum([Vec4; 6]);

impl Frustum {
    pub fn new(view_projection: Mat4) -> Self {
        let [x, y, z, w] = [0, 1, 2, 3].map(|row| view_projection.row(row));
        let planes = [w + x, w - x, w + y, w - y, z, w - z];
        Self(planes.map(|plane| plane / plane.truncate().length().max(f32::MIN_POSITIVE)))
    }

    /// `false` only if no part of the sphere can be seen.
    pub fn contains_sphere(&self, center: Vec3, radius: f32) -> bool {
        self.0
            .iter()
            .all(|plane| plane.dot(center.extend(1.0)) >= -radius)
    }
}

/// What is visible in a scene.
#[derive(Clone, Debug)]
pub struct SceneContents {
    pub meshes: Vec<Arc<MeshAsset>>,
    pub materials: Vec<RenderMaterial>,
    pub instances: Vec<MeshInstance>,
    /// From the space of a mesh to where its bones move it in the world.
    pub bones: Vec<Mat4>,
    /// A directional light with shadows comes first.
    pub lights: Vec<RenderLight>,
    pub shadows: Option<Shadows>,
    pub sky: SkyView,
    /// Whether the scene has a sky of its own, which can be the background.
    pub has_sky: bool,
    /// Sprites and user interfaces, in front of the meshes behind them.
    pub sprites: SpriteGeometry,
}

impl Default for SceneContents {
    fn default() -> Self {
        Self {
            meshes: Vec::new(),
            materials: Vec::new(),
            instances: Vec::new(),
            bones: Vec::new(),
            lights: Vec::new(),
            shadows: None,
            sky: SkyView::none(),
            has_sky: false,
            sprites: SpriteGeometry::default(),
        }
    }
}

/// From where a scene is seen.
#[derive(Clone, Copy, Debug)]
pub struct ViewPoint {
    pub view: Mat4,
    pub projection: Mat4,
    /// The size of the picture in pixels.
    pub size: Vec2,
}

/// Collects the active objects of a scene that are visible from a point.
pub fn collect(scene: &Scene, from: ViewPoint, canvases: ScreenCanvases) -> SceneContents {
    let world = scene.world();
    let mut meshes = MeshCollector::new(world);
    let mut lights = Vec::new();
    let mut shadows = None;
    let mut sky = None;
    let mut sprites = SpriteCollector::new(world, from);
    scene.visit_active(|entity, matrix| {
        // Faster than looking for the entity again for every component.
        let Ok(object) = world.get_entity(entity) else {
            return;
        };
        if let Some(renderer) = object.get::<SpriteRenderer>() {
            sprites.add_sprite(renderer, matrix);
        }
        if let Some(canvas) = object.get::<Canvas>()
            && !is_below_canvas(world, entity)
        {
            sprites.add_canvas(entity, canvas, matrix);
        }
        if let Some(renderer) = object.get::<MeshRenderer>() {
            meshes.add(&renderer.into(), matrix, &[]);
        } else if object.contains::<SkinnedMeshRenderer>() {
            meshes.skinned.push((entity, matrix));
        }
        let mut add_light = |kind, color: Color, intensity: f32| {
            let color = color.to_linear() * intensity.max(0.0);
            lights.push(RenderLight {
                kind,
                position: matrix.w_axis.truncate(),
                direction: forward(matrix),
                color,
            });
            lights.len() - 1
        };
        if let Some(light) = object.get::<DirectionalLight>() {
            let index = add_light(LightKind::Directional, light.color, light.intensity);
            let quality = *world.resource::<ShadowQuality>();
            if light.shadows && shadows.is_none() && quality.distance > 0.0 {
                let strength = light.shadow_strength.clamp(0.0, 1.0);
                shadows = Some((index, Shadows { strength, quality }));
            }
        }
        if let Some(light) = object.get::<PointLight>() {
            let range = light.range.max(0.0);
            add_light(LightKind::Point { range }, light.color, light.intensity);
        }
        if let Some(light) = object.get::<SpotLight>() {
            let cos = |angle: f32| (angle.clamp(0.0, 179.0).to_radians() * 0.5).cos();
            let kind = LightKind::Spot {
                range: light.range.max(0.0),
                outer: cos(light.spot_angle),
                inner: cos(light.inner_spot_angle.min(light.spot_angle)),
            };
            add_light(kind, light.color, light.intensity);
        }
        if sky.is_none()
            && let Some(component) = object.get::<Sky>()
        {
            sky = Some(sky_view(component, matrix, world.resource::<Assets>()));
        }
    });
    let shadows = shadows.map(|(index, shadows)| {
        lights.swap(0, index);
        shadows
    });
    meshes.add_skinned(scene);
    let MeshCollector { mut contents, .. } = meshes;
    contents.lights = lights;
    contents.shadows = shadows;
    contents.has_sky = sky.is_some();
    contents.sky = sky.unwrap_or_else(SkyView::none);
    contents.sprites = sprites.finish(scene, canvases);
    contents
}

/// The sky of a scene, or the one that new scenes have.
pub fn sky_of(scene: &Scene) -> SkyView {
    let world = scene.world();
    let assets = world.resource::<Assets>();
    let mut found = None;
    scene.visit_active(|entity, matrix| {
        if found.is_none()
            && let Some(sky) = world.get::<Sky>(entity)
        {
            found = Some(sky_view(sky, matrix, assets));
        }
    });
    found.unwrap_or_else(|| sky_view(&Sky::default(), Mat4::IDENTITY, assets))
}

fn sky_view(sky: &Sky, matrix: Mat4, assets: &AssetLibrary) -> SkyView {
    let direction = forward(matrix);
    SkyView {
        panorama: assets.texture(sky.panorama.0).cloned(),
        rotation: direction.x.atan2(direction.z),
        colors: [sky.top_color, sky.horizon_color, sky.ground_color].map(Color::to_linear),
        brightness: sky.brightness.max(0.0),
        ambient_intensity: sky.ambient_intensity.max(0.0),
        reflection_intensity: sky.reflection_intensity.max(0.0),
    }
}

/// Numbers meshes and materials, because many objects use the same ones.
struct MeshCollector<'a> {
    world: &'a World,
    assets: &'a Assets,
    contents: SceneContents,
    /// `None` for meshes that do not exist.
    meshes: HashMap<MeshReference, Option<u32>>,
    materials: HashMap<MaterialReference, u32>,
    /// They need the positions of bones, which can come later in the hierarchy.
    skinned: Vec<(Entity, Mat4)>,
}

impl<'a> MeshCollector<'a> {
    fn new(world: &'a World) -> Self {
        Self {
            world,
            assets: world.resource::<Assets>(),
            contents: SceneContents::default(),
            meshes: HashMap::new(),
            materials: HashMap::new(),
            skinned: Vec::new(),
        }
    }

    /// `bones` are the matrices of the bones in the world.
    fn add(&mut self, renderer: &RendererView<'_>, matrix: Mat4, bones: &[Mat4]) {
        let contents = &mut self.contents;
        let mesh = *self.meshes.entry(renderer.mesh).or_insert_with(|| {
            let mesh = renderer.mesh.get(self.assets)?;
            contents.meshes.push(mesh.clone());
            Some(contents.meshes.len() as u32 - 1)
        });
        let Some(mesh) = mesh else {
            return;
        };
        let data = &contents.meshes[mesh as usize].data;
        let Some(sphere) = mesh_sphere(data, matrix, bones) else {
            return;
        };
        let first_bone = data
            .skin
            .as_ref()
            .filter(|_| !bones.is_empty())
            .map(|skin| {
                let first = contents.bones.len() as u32;
                let poses = skin.bind_poses.iter().enumerate();
                contents.bones.extend(
                    poses.map(|(index, pose)| bones.get(index).copied().unwrap_or(matrix) * *pose),
                );
                first
            });
        for sub_mesh in 0..data.sub_meshes.len() as u32 {
            let reference = renderer.materials.get(sub_mesh as usize);
            let reference = reference.copied().unwrap_or_default();
            let material = *self.materials.entry(reference).or_insert_with(|| {
                let material = find_material(self.world, reference).clone();
                let material = RenderMaterial::new(material, self.assets);
                contents.materials.push(material);
                contents.materials.len() as u32 - 1
            });
            contents.instances.push(MeshInstance {
                mesh,
                sub_mesh,
                material,
                transform: matrix,
                color: renderer.color,
                sphere,
                first_bone,
                cast_shadows: renderer.cast_shadows,
                receive_shadows: renderer.receive_shadows,
            });
        }
    }

    fn add_skinned(&mut self, scene: &Scene) {
        let mut matrices = HashMap::new();
        for (entity, matrix) in std::mem::take(&mut self.skinned) {
            let Some(renderer) = self.world.get::<SkinnedMeshRenderer>(entity) else {
                continue;
            };
            let bones: Vec<Mat4> = renderer
                .bones
                .iter()
                .map(|bone| {
                    let bone = bone.get().and_then(|id| scene.entity(id));
                    bone.map_or(matrix, |bone| world_matrix(scene, bone, &mut matrices))
                })
                .collect();
            self.add(&renderer.into(), matrix, &bones);
        }
    }
}

/// The world matrix of a bone. Remembers those above it, which bones have in common.
fn world_matrix(scene: &Scene, entity: Entity, known: &mut HashMap<Entity, Mat4>) -> Mat4 {
    if let Some(matrix) = known.get(&entity) {
        return *matrix;
    }
    let world = scene.world();
    let own = world
        .get::<Transform>(entity)
        .map_or(Mat4::IDENTITY, Transform::matrix);
    let parent = world.get::<ChildOf>(entity).map(ChildOf::parent);
    let matrix = parent.map_or(own, |parent| world_matrix(scene, parent, known) * own);
    known.insert(entity, matrix);
    matrix
}

/// Canvases below others are drawn as a part of them.
pub(crate) fn is_below_canvas(world: &World, entity: Entity) -> bool {
    let parent = |entity: &Entity| world.get::<ChildOf>(*entity).map(ChildOf::parent);
    std::iter::successors(parent(&entity), parent)
        .any(|entity| world.get::<Canvas>(entity).is_some())
}

/// From where the game is seen, with the camera, or `None` if there is no active one.
/// `screen` is the size of the picture in pixels.
pub fn game_camera(scene: &Scene, screen: Vec2) -> Option<(&Camera, ViewPoint)> {
    let world = scene.world();
    let mut best: Option<(&Camera, Mat4)> = None;
    scene.visit_active(|entity: Entity, matrix| {
        if let Some(camera) = world.get::<Camera>(entity)
            && best.is_none_or(|(other, _)| camera.priority > other.priority)
        {
            best = Some((camera, matrix));
        }
    });
    let (camera, matrix) = best?;
    let point = ViewPoint {
        view: view_matrix(matrix),
        projection: camera.projection(screen.x / screen.y.max(1.0)),
        size: screen,
    };
    Some((camera, point))
}

/// The view of the camera used by the game, or `None` if there is no active one.
/// `screen` is the size of the picture in pixels.
pub fn game_view(scene: &Scene, screen: Vec2) -> Option<RenderView> {
    let (camera, point) = game_camera(scene, screen)?;
    Some(RenderView {
        view: point.view,
        projection: point.projection,
        background: camera.background,
        show_sky: camera.background_type == CameraBackground::Sky && !camera.orthographic,
        contents: collect(scene, point, ScreenCanvases::Overlay(screen)),
        lines: Vec::new(),
        background_lines: 0,
    })
}

/// View matrix of a camera with this world matrix. Its scale has no effect.
fn view_matrix(camera: Mat4) -> Mat4 {
    let (_, rotation, position) = camera.to_scale_rotation_translation();
    Mat4::from_rotation_translation(rotation, position).inverse()
}

/// The Z axis of a matrix, or the Z axis of the world if it has no length.
fn forward(matrix: Mat4) -> Vec3 {
    matrix.transform_vector3(Vec3::Z).normalize_or(Vec3::Z)
}

#[cfg(test)]
mod tests {
    use glam::vec3;

    use super::*;

    #[test]
    fn frustum_contains_what_the_camera_sees() {
        let projection = Camera::default().projection(1.0);
        // Looks along Z from the origin, with a vertical angle of 60 degrees.
        let frustum = Frustum::new(projection);
        for (center, radius, expected) in [
            (vec3(0.0, 0.0, 10.0), 0.5, true),
            (vec3(0.0, 0.0, -10.0), 0.5, false),
            (vec3(0.0, 5.0, 10.0), 0.5, true),
            (vec3(0.0, 7.0, 10.0), 0.5, false),
            (vec3(0.0, 7.0, 10.0), 2.0, true),
            (vec3(-20.0, 0.0, 10.0), 1.0, false),
            (vec3(0.0, 0.0, 1100.0), 1.0, false),
        ] {
            assert_eq!(
                frustum.contains_sphere(center, radius),
                expected,
                "{center}"
            );
        }
    }
}
