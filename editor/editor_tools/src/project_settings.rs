use egui::{Panel, RichText, ScrollArea, Ui};
use engine_editor::{EditorContext, EditorWindow};

/// Shows the registered settings pages, with a list of them on the left.
#[derive(Default)]
pub struct ProjectSettingsWindow {
    /// Id of the selected page. `None` selects the first one.
    selected: Option<String>,
}

impl EditorWindow for ProjectSettingsWindow {
    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let Some(project) = ctx.project() else {
            ui.centered_and_justified(|ui| {
                ui.label("Create or open a project in the File menu to change its settings.");
            });
            return;
        };
        let project_name = project.name().to_owned();

        let pages = ctx.settings_pages();
        let selected = self
            .selected
            .as_deref()
            .and_then(|id| pages.iter().find(|page| page.id() == id))
            .or_else(|| pages.iter().next());
        let Some(selected) = selected else {
            return;
        };
        let (selected_id, title) = (selected.id().to_owned(), selected.title().to_owned());

        Panel::left("settings_pages")
            .default_size(150.0)
            .show(ui, |ui| {
                ui.label(RichText::new(project_name).weak());
                ui.add_space(4.0);
                ScrollArea::vertical().show(ui, |ui| {
                    ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
                        for page in ctx.settings_pages().iter() {
                            let is_selected = page.id() == selected_id;
                            if ui.selectable_label(is_selected, page.title()).clicked() {
                                self.selected = Some(page.id().to_owned());
                            }
                        }
                    });
                });
            });
        ScrollArea::vertical()
            .id_salt(&selected_id)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.heading(title);
                ui.add_space(6.0);
                ctx.show_settings_page(&selected_id, ui);
            });
    }
}
