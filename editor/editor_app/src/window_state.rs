use std::{error::Error, sync::Arc};

use egui::{FullOutput, Pos2, Vec2, ViewportId};
use engine_core::EngineContext;
use engine_editor::{Editor, HostId, theme};
use engine_renderer::{RenderOutcome, Renderer, RendererError, UiFrame};
use winit::{
    dpi::{LogicalSize, PhysicalPosition},
    event::WindowEvent,
    event_loop::ActiveEventLoop,
    window::{Window, WindowAttributes, WindowId},
};

/// An OS window with one host of the editor in it.
///
/// Every window has its own egui context. Layouts and text cursors are separate
/// anyway, and this way each window can be drawn on its own.
pub(crate) struct WindowState {
    pub host: HostId,
    egui: egui::Context,
    input: egui_winit::State,
    renderer: Renderer,
    window: Arc<Window>,
    /// There was input since the last frame, so the next one may change things
    /// that other windows show.
    has_input: bool,
}

impl WindowState {
    /// `main` is the main window, unless this is the one being created.
    pub fn new(
        event_loop: &ActiveEventLoop,
        attributes: WindowAttributes,
        host: HostId,
        main: Option<&Self>,
    ) -> Result<Self, Box<dyn Error>> {
        let window = Arc::new(event_loop.create_window(attributes)?);
        let size = window.inner_size();
        let size = [size.width, size.height];
        let renderer = match main {
            Some(main) => main.renderer.for_window(window.clone(), size)?,
            None => Renderer::new(window.clone(), size)?,
        };
        let egui = egui::Context::default();
        theme::apply(&egui);
        let input = egui_winit::State::new(
            egui.clone(),
            ViewportId::ROOT,
            &*window,
            Some(window.scale_factor() as f32),
            None,
            usize::try_from(renderer.max_texture_side()).ok(),
        );
        Ok(Self {
            host,
            egui,
            input,
            renderer,
            window,
            has_input: false,
        })
    }

    pub fn attributes(title: &str, size: Vec2) -> WindowAttributes {
        Window::default_attributes()
            .with_title(title)
            .with_inner_size(LogicalSize::new(size.x, size.y))
    }

    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    pub fn egui(&self) -> &egui::Context {
        &self.egui
    }

    pub fn request_redraw(&self) {
        self.window.request_redraw();
    }

    pub fn focus(&self) {
        self.window.focus_window();
    }

    pub fn set_title(&self, title: &str) {
        self.window.set_title(title);
    }

    /// Converts a position in this window to one on the desktop. `None` where
    /// the window system does not tell, as on Wayland.
    pub fn desktop_position(&self, position: Pos2) -> Option<PhysicalPosition<i32>> {
        let origin = self.window.inner_position().ok()?;
        let scale = self.window.scale_factor() as f32;
        Some(PhysicalPosition::new(
            origin.x + (position.x * scale) as i32,
            origin.y + (position.y * scale) as i32,
        ))
    }

    pub fn handle_event(&mut self, event: &WindowEvent) {
        if let WindowEvent::Resized(size) = event {
            self.renderer.resize([size.width, size.height]);
            self.window.request_redraw();
        }
        if self.input.on_window_event(&self.window, event).repaint {
            self.has_input = true;
            self.window.request_redraw();
        }
    }

    /// Returns whether the other windows should be redrawn as well.
    pub fn draw(
        &mut self,
        editor: &mut Editor,
        engine: &EngineContext,
    ) -> Result<bool, RendererError> {
        let input = self.input.take_egui_input(&self.window);
        let FullOutput {
            platform_output,
            textures_delta,
            shapes,
            pixels_per_point,
            ..
        } = self
            .egui
            .run_ui(input, |ui| editor.ui(self.host, ui, engine));
        self.input
            .handle_platform_output(&self.window, platform_output);

        let frame = UiFrame {
            textures_delta,
            primitives: self.egui.tessellate(shapes, pixels_per_point),
            pixels_per_point,
            viewports: editor.take_viewports(),
        };
        let vertical_sync = editor.uses_vertical_sync();
        self.renderer.set_vertical_sync(vertical_sync);
        let outcome = self.renderer.render(frame, || {
            // Lets the window system decide when the window is redrawn next. Only
            // valid directly before presenting.
            if vertical_sync {
                self.window.pre_present_notify();
            }
        })?;
        editor.set_render_stats(self.host, self.renderer.stats());
        // Images that are loaded in the meantime appear in one of the next pictures.
        if outcome == RenderOutcome::Retry || self.renderer.is_loading() {
            self.window.request_redraw();
        }
        Ok(std::mem::take(&mut self.has_input))
    }
}
