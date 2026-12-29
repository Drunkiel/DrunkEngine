use egui::{Key, PointerButton, Rect, Response, Ui, Vec2 as UiVec2};
use engine_editor::engine_scene::glam::{
    EulerRot, Mat4, Quat, Vec3,
    camera::lh::proj::directx::{orthographic, perspective},
};

const FIELD_OF_VIEW: f32 = 60.0;
const DEGREES_PER_POINT: f32 = 0.25;
/// How much of the Z axis is visible in 2D.
const DEPTH_2D: f32 = 20_000.0;

/// The camera of the Scene window. It is not part of the scene.
pub struct EditorCamera {
    /// The point the camera looks at and turns around.
    pivot: Vec3,
    distance: f32,
    /// Degrees.
    yaw: f32,
    pitch: f32,
    /// Looks along the Z axis without perspective, for sprites and user interfaces.
    pub is_2d: bool,
}

impl Default for EditorCamera {
    fn default() -> Self {
        Self {
            pivot: Vec3::ZERO,
            distance: 12.0,
            yaw: -30.0,
            pitch: 25.0,
            is_2d: false,
        }
    }
}

impl EditorCamera {
    pub fn rotation(&self) -> Quat {
        if self.is_2d {
            return Quat::IDENTITY;
        }
        Quat::from_euler(
            EulerRot::YXZ,
            self.yaw.to_radians(),
            self.pitch.to_radians(),
            0.0,
        )
    }

    pub fn position(&self) -> Vec3 {
        // In 2D, things in front of the pivot have to be visible too.
        let distance = if self.is_2d {
            DEPTH_2D / 2.0
        } else {
            self.distance
        };
        self.pivot - self.rotation() * Vec3::Z * distance
    }

    pub fn pivot(&self) -> Vec3 {
        self.pivot
    }

    pub fn distance(&self) -> f32 {
        self.distance
    }

    pub fn view(&self) -> Mat4 {
        Mat4::from_rotation_translation(self.rotation(), self.position()).inverse()
    }

    pub fn projection(&self, aspect_ratio: f32) -> Mat4 {
        if self.is_2d {
            let height = self.distance * (FIELD_OF_VIEW / 2.0).to_radians().tan();
            let width = height * aspect_ratio.max(0.001);
            return orthographic(-width, width, -height, height, 0.0, DEPTH_2D);
        }
        // Relative to the distance, so that depth stays precise at every zoom.
        let near = (self.distance * 0.005).clamp(0.001, 1.0);
        perspective(
            FIELD_OF_VIEW.to_radians(),
            aspect_ratio.max(0.001),
            near,
            near * 1e5,
        )
    }

    /// Length in the world that covers one point on the screen at `depth`, which has no
    /// influence in 2D.
    pub fn units_per_point(&self, depth: f32, rect: Rect) -> f32 {
        let depth = if self.is_2d { self.distance } else { depth };
        2.0 * depth * (FIELD_OF_VIEW.to_radians() / 2.0).tan() / rect.height().max(1.0)
    }

    /// Moves the camera so that a sphere fills the view.
    pub fn frame(&mut self, center: Vec3, radius: f32) {
        self.pivot = center;
        self.distance = (radius.max(0.1) * 2.5).clamp(0.05, 1e5);
    }

    /// Handles mouse and keyboard. Returns whether the camera uses the pointer, so
    /// that nothing else should.
    pub fn control(&mut self, ui: &Ui, response: &Response) -> bool {
        let (delta, modifiers, scroll) =
            ui.input(|i| (i.pointer.delta(), i.modifiers, i.smooth_scroll_delta.y));
        if response.hovered() && scroll != 0.0 {
            let old = self.distance;
            self.distance = (old * (-scroll * 0.004).exp()).clamp(0.05, 1e5);
            // In 2D, the point under the pointer stays there.
            if self.is_2d
                && let Some(pointer) = response.hover_pos()
            {
                let offset = pointer - response.rect.center();
                let scale = self.units_per_point(0.0, response.rect) * (old / self.distance - 1.0);
                self.pivot += Vec3::new(offset.x, -offset.y, 0.0) * scale;
            }
        }
        let is_moving = response.dragged_by(PointerButton::Middle)
            || (self.is_2d && response.dragged_by(PointerButton::Secondary));
        if is_moving {
            let scale = self.units_per_point(self.distance, response.rect);
            self.pivot += self.rotation() * Vec3::new(-delta.x, delta.y, 0.0) * scale;
            true
        } else if response.dragged_by(PointerButton::Secondary) {
            // Turn around the camera instead of the pivot.
            let position = self.position();
            self.turn(delta);
            self.pivot = position + self.rotation() * Vec3::Z * self.distance;
            self.fly(ui);
            true
        } else if modifiers.alt && !self.is_2d {
            if response.dragged_by(PointerButton::Primary) {
                self.turn(delta);
            }
            true
        } else {
            false
        }
    }

    fn turn(&mut self, delta: UiVec2) {
        self.yaw = (self.yaw + delta.x * DEGREES_PER_POINT) % 360.0;
        self.pitch = (self.pitch + delta.y * DEGREES_PER_POINT).clamp(-89.0, 89.0);
    }

    fn fly(&mut self, ui: &Ui) {
        let (direction, seconds) = ui.input(|i| {
            let axis = |negative, positive| {
                f32::from(u8::from(i.key_down(positive)))
                    - f32::from(u8::from(i.key_down(negative)))
            };
            let direction = Vec3::new(
                axis(Key::A, Key::D),
                axis(Key::Q, Key::E),
                axis(Key::S, Key::W),
            );
            let speed = if i.modifiers.shift { 4.0 } else { 1.0 };
            (direction * speed, i.stable_dt.min(0.1))
        });
        if direction != Vec3::ZERO {
            let speed = self.distance.clamp(1.0, 100.0);
            self.pivot += self.rotation() * direction * speed * seconds;
        }
        // Keys that are held down do not cause new frames.
        ui.ctx().request_repaint();
    }
}
