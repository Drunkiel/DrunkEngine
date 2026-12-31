use egui::{ComboBox, DragValue, Pos2, Rect, Sense, Ui, vec2};
use engine_editor::{
    EditorContext, EditorWindow, PlayState,
    engine_game::InputReader,
    engine_scene::{glam::Vec2, render},
    theme::{self, icons},
};

/// Pictures with more pixels on a side would only cost memory.
const MAX_SIDE: u32 = 7680;

/// The size of the screen that the game is shown for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Resolution {
    /// That of the window.
    #[default]
    Free,
    /// As large as possible with these proportions.
    Aspect(u32, u32),
    /// Exactly this many pixels, which are shown smaller if there is not enough space.
    Pixels(u32, u32),
}

const RESOLUTIONS: [Resolution; 13] = [
    Resolution::Free,
    Resolution::Aspect(16, 9),
    Resolution::Aspect(16, 10),
    Resolution::Aspect(21, 9),
    Resolution::Aspect(4, 3),
    Resolution::Aspect(9, 16),
    Resolution::Pixels(1280, 720),
    Resolution::Pixels(1280, 800),
    Resolution::Pixels(1366, 768),
    Resolution::Pixels(1920, 1080),
    Resolution::Pixels(2560, 1440),
    Resolution::Pixels(3440, 1440),
    Resolution::Pixels(3840, 2160),
];

impl Resolution {
    fn name(self) -> String {
        match self {
            Self::Free => "Free Aspect".to_owned(),
            Self::Aspect(width, height) => format!("{width}:{height}"),
            Self::Pixels(width, height) => format!("{width}x{height}"),
        }
    }

    /// The part of `area` with the picture, and the number of its pixels.
    fn place(self, area: Rect, pixels_per_point: f32) -> (Rect, Vec2) {
        let to_pixels = |size: egui::Vec2| {
            let size = (size * pixels_per_point).round();
            Vec2::new(size.x, size.y).max(Vec2::ONE)
        };
        let (width, height) = match self {
            Self::Free => return (area, to_pixels(area.size())),
            Self::Aspect(width, height) | Self::Pixels(width, height) => {
                (width.max(1) as f32, height.max(1) as f32)
            }
        };
        let mut scale = (area.width() / width).min(area.height() / height);
        if matches!(self, Self::Pixels(..)) {
            // Larger pixels would not show more.
            scale = scale.min(1.0 / pixels_per_point);
        }
        let mut size = vec2(width, height) * scale;
        if matches!(self, Self::Aspect(..)) {
            size = (size * pixels_per_point).round() / pixels_per_point;
        }
        // On whole pixels, so that the picture stays sharp.
        let corner = (area.center() - size / 2.0).to_vec2() * pixels_per_point;
        let corner = corner.round() / pixels_per_point;
        let rect = Rect::from_min_size(Pos2::ZERO + corner, size);
        let pixels = match self {
            Self::Pixels(..) => Vec2::new(width, height),
            _ => to_pixels(size),
        };
        (rect, pixels)
    }
}

/// Shows the scene through the camera of the game, and passes keyboard and mouse to
/// the game.
pub struct GameView {
    input: InputReader,
    resolution: Resolution,
    /// What the user enters as another size.
    custom: [u32; 2],
    /// The size of the picture in the window as a part of its real one.
    scale: f32,
}

impl Default for GameView {
    fn default() -> Self {
        Self {
            input: InputReader::default(),
            resolution: Resolution::default(),
            custom: [1920, 1080],
            scale: 1.0,
        }
    }
}

impl EditorWindow for GameView {
    fn toolbar(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let button = ComboBox::from_id_salt("resolution")
            .selected_text(self.resolution.name())
            .width(110.0)
            .height(440.0)
            .show_ui(ui, |ui| {
                for resolution in RESOLUTIONS {
                    ui.selectable_value(&mut self.resolution, resolution, resolution.name());
                }
                ui.separator();
                ui.horizontal(|ui| {
                    for side in &mut self.custom {
                        ui.add(DragValue::new(side).range(16..=MAX_SIDE).speed(2));
                    }
                    if ui.button("Use").clicked() {
                        let [width, height] = self.custom;
                        self.resolution = Resolution::Pixels(width, height);
                        ui.close();
                    }
                });
            });
        button
            .response
            .on_hover_text("The size of the screen that the game is shown for");
        let size = ctx.scene().screen_size();
        let mut text = format!("{}x{}", size.x, size.y);
        if self.scale < 0.995 {
            text = format!("{text}, shown at {:.0}%", self.scale * 100.0);
        }
        ui.weak(text);
    }

    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let area = ui.available_rect_before_wrap();
        if !area.is_positive() {
            return;
        }
        let pixels_per_point = ui.ctx().pixels_per_point();
        let (rect, screen) = self.resolution.place(area, pixels_per_point);
        self.scale = rect.width() * pixels_per_point / screen.x;
        let response = ui.allocate_rect(area, Sense::click_and_drag());
        if ctx.scene().play_state() == PlayState::Playing && ctx.is_focused() {
            let is_inside = response
                .hover_pos()
                .is_some_and(|pointer| rect.contains(pointer));
            let is_over = is_inside || response.dragged();
            let input = self.input.read(ui, rect, screen, is_over);
            ctx.scene_mut().add_input(input);
            if let Some(text) = ctx.scene_mut().take_copied_text() {
                ui.ctx().copy_text(text);
            }
        } else if ctx.scene().scripting().input.is_focused() {
            self.input = InputReader::default();
            ctx.scene_mut().release_input();
        }
        ctx.scene_mut().set_screen_size(screen);
        match render::game_view(ctx.scene().scene(), screen) {
            Some(view) => {
                let size = [screen.x as u32, screen.y as u32];
                let shape = ctx.scaled_scene_shape(rect, size, view);
                ui.painter().add(shape);
            }
            None => {
                let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area));
                theme::empty_state(&mut ui, icons::CAMERA, "The scene has no active camera.");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::pos2;

    use super::*;

    #[test]
    fn pictures_keep_their_proportions() {
        let area = Rect::from_min_size(pos2(10.0, 20.0), vec2(800.0, 400.0));
        let place = |resolution: Resolution, scale| resolution.place(area, scale);
        assert_eq!(
            place(Resolution::Free, 2.0),
            (area, Vec2::new(1600.0, 800.0))
        );
        let (rect, pixels) = place(Resolution::Aspect(1, 1), 1.0);
        assert_eq!(
            rect,
            Rect::from_min_size(pos2(210.0, 20.0), vec2(400.0, 400.0))
        );
        assert_eq!(pixels, Vec2::splat(400.0));
        // Large pictures are shown smaller, small ones are not enlarged.
        let (rect, pixels) = place(Resolution::Pixels(3200, 800), 1.0);
        assert_eq!(
            (rect.size(), pixels),
            (vec2(800.0, 200.0), Vec2::new(3200.0, 800.0))
        );
        let (rect, _) = place(Resolution::Pixels(200, 100), 2.0);
        assert_eq!(rect.size(), vec2(100.0, 50.0));
    }
}
