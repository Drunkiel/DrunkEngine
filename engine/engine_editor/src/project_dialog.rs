use std::{
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, TryRecvError, channel},
    thread,
};

use egui::{Context, Frame, Id, Modal, RichText, TextEdit, Ui};

use crate::theme;

const WIDTH: f32 = 420.0;

/// What the user decided in a [`ProjectDialog`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ProjectRequest {
    Create { location: PathBuf, name: String },
    Open(PathBuf),
}

enum Kind {
    Create { name: String },
    Open,
}

/// Asks for the folder of a project to create or open.
///
/// The path can always be typed, because the system dialog behind "Browse" is
/// not available on every desktop.
pub(crate) struct ProjectDialog {
    kind: Kind,
    folder: String,
    error: Option<String>,
    browsing: Option<Receiver<Option<PathBuf>>>,
}

pub(crate) enum DialogResult {
    Pending,
    Cancelled,
    Confirmed(ProjectRequest),
}

impl ProjectDialog {
    pub fn create(location: &Path) -> Self {
        let name = "New Project".to_owned();
        Self::new(Kind::Create { name }, location)
    }

    pub fn open(folder: &Path) -> Self {
        Self::new(Kind::Open, folder)
    }

    fn new(kind: Kind, folder: &Path) -> Self {
        Self {
            kind,
            folder: folder.display().to_string(),
            error: None,
            browsing: None,
        }
    }

    /// Explains why the last request failed. The dialog stays open.
    pub fn set_error(&mut self, error: String) {
        self.error = Some(error);
    }

    pub fn show(&mut self, ctx: &Context) -> DialogResult {
        self.receive_folder();
        let frame = Frame::popup(&ctx.global_style()).inner_margin(10);
        let modal = Modal::new(Id::new("project_dialog"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(WIDTH);
                self.contents(ui)
            });
        // A click next to the dialog must not discard what was typed, and
        // Escape must not close it while the system dialog is open.
        let clicked_outside = modal.backdrop_response.clicked();
        if modal.should_close() && !clicked_outside && self.browsing.is_none() {
            return DialogResult::Cancelled;
        }
        modal.inner
    }

    fn contents(&mut self, ui: &mut Ui) -> DialogResult {
        let (title, folder_label, confirm) = match &self.kind {
            Kind::Create { .. } => ("New Project", "Location", "Create"),
            Kind::Open => ("Open Project", "Folder", "Open"),
        };
        ui.heading(title);
        ui.add_space(6.0);
        if let Kind::Create { name } = &mut self.kind {
            theme::property(ui, "Name", |ui| {
                ui.add(TextEdit::singleline(name).desired_width(f32::INFINITY));
            });
        }
        let browsing = self.browsing.is_some();
        theme::property(ui, folder_label, |ui| {
            ui.add_enabled_ui(!browsing, |ui| {
                if ui.button("Browse…").clicked() {
                    self.browsing = Some(browse(ui.ctx(), title, &self.folder));
                }
            });
            ui.add(TextEdit::singleline(&mut self.folder).desired_width(f32::INFINITY));
        });
        if let Some(error) = &self.error {
            ui.label(RichText::new(error).color(theme::ERROR));
        }
        ui.add_space(6.0);
        let mut result = DialogResult::Pending;
        ui.horizontal(|ui| {
            if ui.button(confirm).clicked() {
                self.error = None;
                let folder = PathBuf::from(self.folder.trim());
                result = DialogResult::Confirmed(match &self.kind {
                    Kind::Create { name } => ProjectRequest::Create {
                        location: folder,
                        name: name.clone(),
                    },
                    Kind::Open => ProjectRequest::Open(folder),
                });
            }
            if ui.button("Cancel").clicked() {
                result = DialogResult::Cancelled;
            }
        });
        result
    }

    fn receive_folder(&mut self) {
        let Some(receiver) = &self.browsing else {
            return;
        };
        match receiver.try_recv() {
            Ok(folder) => {
                if let Some(folder) = folder {
                    self.folder = folder.display().to_string();
                }
                self.browsing = None;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => self.browsing = None,
        }
    }
}

/// Opens the folder dialog of the system on another thread, so that the editor
/// keeps drawing in the meantime.
fn browse(ctx: &Context, title: &str, start: &str) -> Receiver<Option<PathBuf>> {
    let (sender, receiver) = channel();
    let ctx = ctx.clone();
    let mut dialog = rfd::FileDialog::new().set_title(title);
    if Path::new(start).is_dir() {
        dialog = dialog.set_directory(start);
    }
    thread::spawn(move || {
        // Fails only if the editor has closed its own dialog already.
        let _ = sender.send(dialog.pick_folder());
        ctx.request_repaint();
    });
    receiver
}
