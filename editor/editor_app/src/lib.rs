//! Runs the editor in OS windows.
//!
//! Other binaries can use [`EditorApp`] to build an editor with their own set
//! of extensions, without changing any engine or editor crate.

mod window_state;

use std::{
    collections::BTreeMap,
    error::Error,
    sync::{Mutex, PoisonError},
    time::Instant,
};

use egui::vec2;
use engine_core::{EngineContext, LogBuffer};
use engine_editor::{DetachedHost, Editor, EditorExtension, HostId, RegistryError};
use window_state::WindowState;
use winit::{
    application::ApplicationHandler,
    event::{StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    window::WindowId,
};

const APP_NAME: &str = "Experimental Rust Game Engine";

/// Sent by egui, possibly from another thread, when a window needs to be redrawn.
#[derive(Clone, Copy, Debug)]
struct RepaintAt {
    window: WindowId,
    time: Instant,
}

pub struct EditorApp {
    editor: Editor,
    engine: EngineContext,
    proxy: Option<EventLoopProxy<RepaintAt>>,
    /// Created when the event loop starts, dropped before it ends.
    windows: BTreeMap<HostId, WindowState>,
    titles: BTreeMap<HostId, String>,
    repaints: BTreeMap<WindowId, Instant>,
    /// An error that ended the event loop.
    failure: Option<Box<dyn Error>>,
}

impl EditorApp {
    pub fn new(log: LogBuffer) -> Self {
        Self {
            editor: Editor::default(),
            engine: EngineContext::new(log),
            proxy: None,
            windows: BTreeMap::new(),
            titles: BTreeMap::new(),
            repaints: BTreeMap::new(),
            failure: None,
        }
    }

    pub fn with_extension(
        mut self,
        extension: &dyn EditorExtension,
    ) -> Result<Self, RegistryError> {
        self.editor.add_extension(extension)?;
        Ok(self)
    }

    /// Shows the editor and returns once the user closes it.
    pub fn run(mut self) -> Result<(), Box<dyn Error>> {
        let event_loop = EventLoop::<RepaintAt>::with_user_event().build()?;
        self.proxy = Some(event_loop.create_proxy());
        self.editor.start(&self.engine);
        event_loop.run_app(&mut self)?;
        match self.failure.take() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, error: Box<dyn Error>) {
        self.failure = Some(error);
        event_loop.exit();
    }

    fn create_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        host: &DetachedHost,
    ) -> Result<(), Box<dyn Error>> {
        let mut attributes = WindowState::attributes(&host.title, host.size);
        let position = host
            .origin
            .and_then(|(source, position)| self.windows.get(&source)?.desktop_position(position));
        if let Some(position) = position {
            attributes = attributes.with_position(position);
        }
        let main = self.windows.get(&HostId::MAIN);
        let state = WindowState::new(event_loop, attributes, host.id, main)?;

        if let Some(proxy) = &self.proxy {
            let window = state.id();
            let proxy = Mutex::new(proxy.clone());
            state.egui().set_request_repaint_callback(move |info| {
                // A delay too long to represent means "no repaint needed".
                if let Some(time) = Instant::now().checked_add(info.delay) {
                    let proxy = proxy.lock().unwrap_or_else(PoisonError::into_inner);
                    // Fails only when the event loop has already ended.
                    let _ = proxy.send_event(RepaintAt { window, time });
                }
            });
        }
        state.request_redraw();
        self.titles.insert(host.id, host.title.clone());
        self.windows.insert(host.id, state);
        Ok(())
    }

    /// Makes the OS windows match the hosts of the editor.
    fn update_windows(&mut self, event_loop: &ActiveEventLoop) {
        let hosts = self.editor.detached_hosts();
        self.windows
            .retain(|id, _| *id == HostId::MAIN || hosts.iter().any(|host| host.id == *id));
        for host in &hosts {
            if self.windows.contains_key(&host.id) {
                self.set_title(host.id, &host.title);
            } else if let Err(error) = self.create_window(event_loop, host) {
                // Keep the editor running. Its windows are closed instead of
                // being open without a way to see them.
                log::error!("could not open a window: {error}");
                self.editor.close_host(host.id, &self.engine);
            }
        }

        self.set_title(HostId::MAIN, &self.main_title());

        if let Some(host) = self.editor.take_focus_request()
            && let Some(window) = self.windows.get(&host)
        {
            window.focus();
        }
    }

    fn main_title(&self) -> String {
        format!("{} - {APP_NAME}", self.editor.title())
    }

    fn set_title(&mut self, host: HostId, title: &str) {
        if self
            .titles
            .get(&host)
            .is_none_or(|current| current != title)
            && let Some(window) = self.windows.get(&host)
        {
            window.set_title(title);
            self.titles.insert(host, title.to_owned());
        }
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop, host: HostId) {
        let Some(window) = self.windows.get_mut(&host) else {
            return;
        };
        let start = Instant::now();
        let result = window.draw(&mut self.editor, &self.engine);
        self.engine.frame_stats_mut().record(start.elapsed());

        match result {
            Ok(redraw_others) => {
                if redraw_others {
                    for (id, window) in &self.windows {
                        if *id != host {
                            window.request_redraw();
                        }
                    }
                }
                if self.editor.exit_requested() {
                    event_loop.exit();
                } else {
                    self.update_windows(event_loop);
                }
            }
            Err(error) => self.fail(event_loop, error.into()),
        }
    }
}

impl ApplicationHandler<RepaintAt> for EditorApp {
    fn new_events(&mut self, _event_loop: &ActiveEventLoop, _cause: StartCause) {
        let now = Instant::now();
        let windows = &self.windows;
        self.repaints.retain(|id, time| {
            if *time > now {
                return true;
            }
            if let Some(window) = windows.values().find(|w| w.id() == *id) {
                window.request_redraw();
            }
            false
        });
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if !self.windows.is_empty() {
            return;
        }
        let main = DetachedHost {
            id: HostId::MAIN,
            title: self.main_title(),
            size: vec2(1280.0, 720.0),
            origin: None,
        };
        match self.create_window(event_loop, &main) {
            Ok(()) => self.update_windows(event_loop),
            Err(error) => self.fail(event_loop, error),
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: RepaintAt) {
        self.repaints
            .entry(event.window)
            .and_modify(|time| *time = event.time.min(*time))
            .or_insert(event.time);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(window) = self.windows.values_mut().find(|w| w.id() == id) else {
            return;
        };
        let host = window.host;
        match event {
            WindowEvent::RedrawRequested => self.redraw(event_loop, host),
            WindowEvent::CloseRequested if host == HostId::MAIN => {
                self.editor.request_exit();
                if self.editor.exit_requested() {
                    event_loop.exit();
                } else {
                    // Shows the question about unsaved changes.
                    window.request_redraw();
                }
            }
            WindowEvent::CloseRequested => {
                self.editor.close_host(host, &self.engine);
                self.update_windows(event_loop);
                // The Window menu shows which windows are open.
                if let Some(main) = self.windows.get(&HostId::MAIN) {
                    main.request_redraw();
                }
            }
            event => window.handle_event(&event),
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Sleep until there is input or egui wants to be redrawn.
        event_loop.set_control_flow(match self.repaints.values().min() {
            Some(time) => ControlFlow::WaitUntil(*time),
            None => ControlFlow::Wait,
        });
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.editor.save_project();
        // Windows, surfaces and the clipboard need the display connection, which
        // closes together with the event loop.
        self.windows.clear();
    }
}
