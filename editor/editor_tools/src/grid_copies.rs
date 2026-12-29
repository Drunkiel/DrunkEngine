use egui::{Button, Ui};
use engine_editor::{
    EditorContext, EditorWindow,
    engine_scene::{
        ObjectId, Scene,
        components::MeshRenderer,
        glam::{Vec2, Vec3, vec3},
        sprites::outlines,
    },
    theme,
};

use crate::reflect_ui;

/// More objects take long to create, and are more than the engine is made for.
const MAX_COPIES: u64 = 100_000;

/// Repeats the selected objects in up to three directions, for example to fill a scene
/// that measures performance.
pub struct GridCopies {
    counts: [u32; 3],
    spacing: Vec3,
    group: bool,
}

impl Default for GridCopies {
    fn default() -> Self {
        Self {
            counts: [10, 1, 10],
            spacing: Vec3::splat(1.5),
            group: true,
        }
    }
}

impl EditorWindow for GridCopies {
    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let scene = ctx.scene_mut();
        let roots = scene.selected_roots();
        if roots.is_empty() {
            ui.label("Select the objects to copy.");
            return;
        }
        for (label, count) in ["Count X", "Count Y", "Count Z"]
            .into_iter()
            .zip(&mut self.counts)
        {
            reflect_ui::number_row(ui, label, count, Some(&(1..=1000)), 0.1, false);
        }
        reflect_ui::vector(ui, "Spacing", self.spacing.as_mut(), 0.05);
        theme::property(ui, "", |ui| {
            let button = ui.button("Use Size of Objects");
            if button
                .on_hover_text("Copies touch each other without a gap")
                .clicked()
                && let Some(size) = size(scene.scene(), &roots, scene.screen_size())
            {
                self.spacing = size;
            }
        });
        reflect_ui::bool_row(ui, "Group Copies", &mut self.group, false);
        ui.add_space(6.0);

        let cells: u64 = self.counts.iter().map(|count| u64::from(*count)).product();
        let copies = (cells - 1) * roots.len() as u64;
        let is_possible = (1..=MAX_COPIES).contains(&copies);
        ui.label(if copies > MAX_COPIES {
            format!("{copies} copies are too many; {MAX_COPIES} are possible")
        } else {
            format!("{copies} new objects, besides the selected ones")
        });
        if ui.add_enabled(is_possible, Button::new("Create")).clicked() {
            scene.duplicate_as_grid(self.counts, self.spacing, self.group);
        }
    }
}

/// The size of a box around all meshes, sprites and elements on and below the objects.
fn size(scene: &Scene, objects: &[ObjectId], screen: Vec2) -> Option<Vec3> {
    let corners = objects
        .iter()
        .flat_map(|id| scene.descendants(Some(*id)))
        .filter_map(|id| {
            let mesh = scene.component::<MeshRenderer>(id)?.mesh;
            Some(mesh.bounding_box(scene.world_matrix(id)))
        })
        .flatten();
    let below: Vec<_> = objects
        .iter()
        .flat_map(|id| scene.descendants(Some(*id)))
        .collect();
    let sprites = outlines(scene, &below, screen);
    let corners = corners.chain(sprites.iter().flat_map(|(_, corners)| *corners));
    let (min, max) = corners.fold(
        (Vec3::INFINITY, Vec3::NEG_INFINITY),
        |(min, max), corner| (min.min(corner), max.max(corner)),
    );
    let round = |value: f32| (value * 1000.0).round() / 1000.0;
    let size = max - min;
    size.is_finite()
        .then(|| vec3(round(size.x), round(size.y), round(size.z)))
}
