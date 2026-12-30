use egui::{RichText, Ui};
use engine_project::{Project, SettingsSection};

use crate::{
    RegistryError, SceneEditor,
    theme::{
        self,
        icons::{self, Icon},
    },
};

type DrawPage = Box<dyn Fn(&mut Ui, &mut Project, &SceneEditor)>;

/// A page of the Project Settings window.
pub struct SettingsPage {
    id: &'static str,
    title: String,
    icon: Icon,
    draw: DrawPage,
}

impl SettingsPage {
    /// `draw` shows the controls for a section and changes it in place. Loading
    /// and saving are done by the editor.
    pub fn new<T: SettingsSection>(
        title: impl Into<String>,
        draw: impl Fn(&mut Ui, &mut T) + 'static,
    ) -> Self {
        Self::with_project(title, move |ui, section, _| draw(ui, section))
    }

    /// Like [`new`](Self::new), for pages that also need to know other sections.
    pub fn with_project<T: SettingsSection>(
        title: impl Into<String>,
        draw: impl Fn(&mut Ui, &mut T, &mut Project) + 'static,
    ) -> Self {
        Self::with_scene(title, move |ui, section, project, _| {
            draw(ui, section, project)
        })
    }

    /// Like [`with_project`](Self::with_project), for pages that also show components or
    /// assets.
    pub fn with_scene<T: SettingsSection>(
        title: impl Into<String>,
        draw: impl Fn(&mut Ui, &mut T, &mut Project, &SceneEditor) + 'static,
    ) -> Self {
        Self {
            id: T::ID,
            title: title.into(),
            icon: icons::COMPONENT,
            draw: Box::new(move |ui, project, scene| draw_section(ui, project, scene, &draw)),
        }
    }

    /// Shown in the list of pages.
    pub fn with_icon(mut self, icon: Icon) -> Self {
        self.icon = icon;
        self
    }

    pub fn icon(&self) -> Icon {
        self.icon
    }

    /// The id of the section the page edits.
    pub fn id(&self) -> &str {
        self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }
}

fn draw_section<T: SettingsSection>(
    ui: &mut Ui,
    project: &mut Project,
    scene: &SceneEditor,
    draw: &impl Fn(&mut Ui, &mut T, &mut Project, &SceneEditor),
) {
    let result = match project.settings.get::<T>() {
        Ok(mut section) => {
            draw(ui, &mut section, project, scene);
            project.settings.set(&section).map(|_| ())
        }
        Err(error) => {
            ui.label(RichText::new(error.to_string()).color(theme::ERROR));
            ui.label("The file is left unchanged until you replace it.");
            if ui.button("Replace with Defaults").clicked() {
                project.settings.set(&T::default()).map(|_| ())
            } else {
                Ok(())
            }
        }
    };
    if let Err(error) = result {
        log::error!("could not change project settings: {error}");
    }
}

/// All pages of the Project Settings window, in registration order.
#[derive(Default)]
pub struct SettingsRegistry {
    pages: Vec<SettingsPage>,
}

impl SettingsRegistry {
    pub(crate) fn register(&mut self, page: SettingsPage) -> Result<(), RegistryError> {
        if self.pages.iter().any(|p| p.id == page.id) {
            return Err(RegistryError::DuplicateId(page.id.to_owned()));
        }
        self.pages.push(page);
        Ok(())
    }

    pub fn iter(&self) -> impl Iterator<Item = &SettingsPage> {
        self.pages.iter()
    }

    pub(crate) fn show(&self, id: &str, ui: &mut Ui, project: &mut Project, scene: &SceneEditor) {
        if let Some(page) = self.pages.iter().find(|p| p.id == id) {
            (page.draw)(ui, project, scene);
        }
    }
}
