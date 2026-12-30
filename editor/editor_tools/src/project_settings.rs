use egui::{Frame, Margin, Panel, ScrollArea, Ui};
use engine_editor::{
    EditorContext, EditorWindow,
    theme::{self, icons},
};

/// Shows the registered settings pages, with a list of them on the left.
#[derive(Default)]
pub struct ProjectSettingsWindow {
    /// Id of the selected page. `None` selects the first one.
    selected: Option<String>,
}

impl EditorWindow for ProjectSettingsWindow {
    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let Some(project) = ctx.project() else {
            let text = "Create or open a project in the File menu to change its settings.";
            theme::empty_state(ui, icons::SETTINGS, text);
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
            .default_size(170.0)
            .show(ui, |ui| {
                ui.weak(project_name);
                ui.add_space(theme::SPACE);
                ScrollArea::vertical().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for page in ctx.settings_pages().iter() {
                        let is_selected = page.id() == selected_id;
                        let color = if is_selected {
                            theme::TEXT_STRONG
                        } else {
                            theme::TEXT_WEAK
                        };
                        let row =
                            theme::list_row(ui, page.icon(), color, page.title(), 0, is_selected);
                        if row.clicked() {
                            self.selected = Some(page.id().to_owned());
                        }
                    }
                });
            });
        ScrollArea::vertical()
            .id_salt(&selected_id)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let margin = Margin {
                    left: 8,
                    ..Margin::ZERO
                };
                Frame::new().inner_margin(margin).show(ui, |ui| {
                    ui.heading(title);
                    ui.add_space(theme::SPACE);
                    ctx.show_settings_page(&selected_id, ui);
                });
            });
    }
}
