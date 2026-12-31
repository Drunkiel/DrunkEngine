//! The Animator window: the states of an animator controller and the ways between them.

mod graph;
mod properties;

use std::path::PathBuf;

use egui::{DragValue, Frame, Margin, Panel, ScrollArea, TextEdit, Ui};
use engine_editor::{
    EditorContext, EditorWindow, PlayState, SceneEditor,
    engine_animation::{Animators, LayerStatus},
    engine_assets::animation::{
        ControllerAsset, ControllerData, Layer, MachineId, Parameter, ParameterKind, StateId, TOP,
        TransitionSource, TransitionTarget,
    },
    engine_scene::{ObjectId, animation::Animator},
    theme::{self, icons, kind},
};

use graph::View;

/// What the properties on the right belong to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Selection {
    #[default]
    Layer,
    State(StateId),
    Machine(MachineId),
    /// The transitions between two nodes, and the one of them that is shown.
    Transition(TransitionSource, TransitionTarget, usize),
}

/// Edits the controller that is selected in the Project window, or that of the selected
/// object. While the game is running, it shows what the Animator of the object does.
#[derive(Default)]
pub struct AnimatorWindow {
    path: Option<PathBuf>,
    /// That of the file which `data` was read from.
    version: u64,
    data: ControllerData,
    is_changed: bool,
    layer: usize,
    /// The state machine whose inside is shown. 0 for the layer itself.
    machine: MachineId,
    selection: Selection,
    view: View,
    shows_layers: bool,
}

/// The Animator that is shown while the game is running.
struct Live {
    object: ObjectId,
    layers: Vec<LayerStatus>,
    parameters: Vec<f32>,
}

impl EditorWindow for AnimatorWindow {
    fn toolbar(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        self.follow_selection(ctx.scene());
        let Some(path) = &self.path else {
            return;
        };
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
        icons::ANIMATOR.paint(ui.painter(), rect.shrink(2.0), kind::ANIMATION);
        ui.label(name);
        self.machine_path(ui);
        theme::tool_separator(ui);
        if theme::icon_button(ui, icons::SELECT_ALL, "Show all states").clicked() {
            self.view.fit_soon();
        }
        if self.view.is_connecting() {
            ui.weak("Click the state that the transition leads to, or press Escape.");
        }
    }

    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        if self.path.is_none() {
            let text = "Select an object with an Animator, or an animator controller in the \
                        Project window. The Animation window makes both when it creates a clip.";
            theme::empty_state(ui, icons::ANIMATOR, text);
            return;
        }
        let live = self.live(ctx.scene());
        let old = self.data.clone();
        let margin = Frame::new()
            .fill(theme::SIDEBAR)
            .inner_margin(Margin::same(6));
        // The graph is the largest part, also in a small window.
        let width = ui.available_width();
        Panel::left("animator_lists")
            .default_size((width * 0.23).clamp(170.0, 220.0))
            .frame(margin)
            .show(ui, |ui| self.lists(ui, ctx.scene_mut(), live.as_ref()));
        Panel::right("animator_properties")
            .default_size((width * 0.31).clamp(220.0, 300.0))
            .frame(margin)
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.properties(ui, ctx.scene()));
            });
        let has_keys = ctx.is_focused() && !ui.ctx().text_edit_focused();
        let assets = ctx.scene().assets().clone();
        self.graph(ui, &assets, live.as_ref(), has_keys);

        self.is_changed |= self.data != old;
        // A whole action of the user is one step for Undo.
        let is_busy = ui.input(|input| input.pointer.any_down()) || ui.ctx().text_edit_focused();
        if self.is_changed && !is_busy {
            self.save(ctx.scene_mut());
        }
    }

    fn on_close(&mut self, ctx: &mut EditorContext<'_>) {
        self.save(ctx.scene_mut());
    }
}

impl AnimatorWindow {
    /// The layer and the state machines around what is shown. A click leads back to them.
    fn machine_path(&mut self, ui: &mut Ui) {
        let layer = &self.data.layers[self.layer];
        if self.data.layers.len() < 2 && layer.machines.is_empty() {
            return;
        }
        theme::tool_separator(ui);
        let above = layer.machines_above(self.machine);
        let mut path: Vec<_> = above.map(|m| (m.id, m.name.clone())).collect();
        path.push((TOP, layer.name.clone()));
        path.reverse();
        let mut opened = None;
        for (index, (id, name)) in path.iter().enumerate() {
            if index > 0 {
                ui.weak("›");
            }
            if *id == self.machine {
                ui.label(name);
            } else if ui.selectable_label(false, name).clicked() {
                opened = Some(*id);
            }
        }
        if let Some(id) = opened {
            self.open_machine(id);
        }
    }

    fn follow_selection(&mut self, scene: &SceneEditor) {
        if self.is_changed {
            return;
        }
        let assets = scene.assets();
        let file = scene
            .selected_asset()
            .and_then(|path| assets.controller_at(path));
        let object = scene.selection().and_then(|id| scene.animator_of(id));
        let animator = object.and_then(|id| scene.scene().component::<Animator>(id));
        let used = animator.and_then(|animator| assets.controller(animator.controller.0));
        let current = self
            .path
            .as_ref()
            .and_then(|path| assets.controller_at(path));
        match file.or(used).or(current) {
            Some(controller) => self.open(controller),
            None => {
                self.path = None;
                self.version = 0;
            }
        }
    }

    fn open(&mut self, controller: &ControllerAsset) {
        if self.version == controller.version {
            return;
        }
        let is_same = self.path.as_ref() == Some(&controller.path);
        self.path = Some(controller.path.clone());
        self.version = controller.version;
        self.data = controller.data.clone();
        if self.data.layers.is_empty() {
            self.data.layers.push(Layer::default());
        }
        if !is_same {
            self.layer = 0;
            self.machine = TOP;
            self.selection = Selection::Layer;
            self.view.fit_soon();
        }
        self.layer = self.layer.min(self.data.layers.len() - 1);
        self.keep_selection_valid();
    }

    /// Something else may have been removed, also by Undo.
    fn keep_selection_valid(&mut self) {
        let layer = &self.data.layers[self.layer];
        if self.machine != TOP && layer.machine(self.machine).is_none() {
            self.machine = TOP;
            self.view.fit_soon();
        }
        let exists = match self.selection {
            Selection::Layer => true,
            Selection::State(id) => layer.state(id).is_some(),
            Selection::Machine(id) => layer.machine(id).is_some(),
            Selection::Transition(from, to, index) => {
                let transitions = layer.transitions.iter();
                transitions.filter(|t| t.from == from && t.to == to).count() > index
            }
        };
        if !exists {
            self.selection = Selection::Layer;
        }
    }

    fn save(&mut self, scene: &mut SceneEditor) {
        if !std::mem::take(&mut self.is_changed) {
            return;
        }
        for layer in &mut self.data.layers {
            for index in 0..layer.states.len() {
                let state = &layer.states[index];
                let name = layer.unused_name(state.name.trim(), state.id);
                layer.states[index].name = name;
            }
            for index in 0..layer.machines.len() {
                let machine = &layer.machines[index];
                let name = machine.name.trim();
                let name = layer.unused_machine_name(name, machine.id, machine.parent);
                layer.machines[index].name = name;
            }
        }
        let Some(path) = &self.path else {
            return;
        };
        if let Err(error) = scene.write_file(path, &self.data) {
            log::error!("could not save the animator controller: {error}");
        }
        if let Some(controller) = scene.assets().controller_at(path) {
            self.version = controller.version;
        }
    }

    fn live(&self, scene: &SceneEditor) -> Option<Live> {
        if scene.play_state() == PlayState::Stopped {
            return None;
        }
        let controller = scene.assets().controller_at(self.path.as_ref()?)?;
        let uses_controller = |id: &ObjectId| {
            let animator = scene.scene().component::<Animator>(*id);
            animator.is_some_and(|animator| animator.controller.0 == controller.id)
        };
        // Without a selection, the first object that uses the controller.
        let selected = scene.selection().and_then(|id| scene.animator_of(id));
        let object = selected.filter(uses_controller).or_else(|| {
            let objects = scene.scene().descendants(None);
            objects.into_iter().find(uses_controller)
        })?;
        let entity = scene.scene().entity(object)?;
        let (layers, parameters) = Animators::status(scene.scene().world(), entity)?;
        Some(Live {
            object,
            layers,
            parameters,
        })
    }

    // Layers and parameters

    fn lists(&mut self, ui: &mut Ui, scene: &mut SceneEditor, live: Option<&Live>) {
        ui.horizontal(|ui| {
            for (layers, title) in [(false, "Parameters"), (true, "Layers")] {
                if ui
                    .selectable_label(self.shows_layers == layers, title)
                    .clicked()
                {
                    self.shows_layers = layers;
                }
            }
        });
        ui.add_space(4.0);
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.shows_layers {
                    self.layers(ui);
                } else {
                    self.parameters(ui, scene, live);
                }
            });
    }

    fn layers(&mut self, ui: &mut Ui) {
        let count = self.data.layers.len();
        let mut moved = None;
        let mut removed = None;
        for index in 0..count {
            let name = self.data.layers[index].name.clone();
            let is_open = index == self.layer;
            let row = theme::list_row(ui, icons::SCENE, kind::ANIMATION, &name, 0, is_open);
            if row.clicked() {
                self.layer = index;
                self.machine = TOP;
                self.selection = Selection::Layer;
                self.view.fit_soon();
            }
            row.context_menu(|ui| {
                theme::style_menu(ui);
                // The first one is the base of all others.
                ui.add_enabled_ui(index > 1, |ui| {
                    if theme::menu_item(ui, "Move Up", false).clicked() {
                        moved = Some(index - 1);
                        ui.close();
                    }
                });
                ui.add_enabled_ui(index > 0 && index + 1 < count, |ui| {
                    if theme::menu_item(ui, "Move Down", false).clicked() {
                        moved = Some(index);
                        ui.close();
                    }
                });
                ui.add_enabled_ui(index > 0, |ui| {
                    let title = "Delete Layer";
                    if theme::menu_entry(ui, icons::TRASH, theme::TEXT, title).clicked() {
                        removed = Some(index);
                        ui.close();
                    }
                });
            });
        }
        if let Some(index) = moved {
            self.data.layers.swap(index, index + 1);
            self.layer = 0;
            self.machine = TOP;
            self.selection = Selection::Layer;
        }
        if let Some(index) = removed {
            self.data.layers.remove(index);
            self.layer = 0;
            self.machine = TOP;
            self.selection = Selection::Layer;
            self.view.fit_soon();
        }
        ui.add_space(theme::SPACE);
        if ui.button("Add Layer").clicked() {
            let names = self.data.layers.iter().map(|layer| layer.name.as_str());
            let name = unused_name("New Layer", names);
            self.data.layers.push(Layer {
                name,
                ..Layer::default()
            });
            self.layer = self.data.layers.len() - 1;
            self.machine = TOP;
            self.selection = Selection::Layer;
            self.view.fit_soon();
        }
    }

    fn parameters(&mut self, ui: &mut Ui, scene: &mut SceneEditor, live: Option<&Live>) {
        let mut removed = None;
        let mut renamed = None;
        for (index, parameter) in self.data.parameters.iter_mut().enumerate() {
            // While the game is running, its value is shown and changed instead of that at the
            // start.
            let current = live.and_then(|live| live.parameters.get(index).copied());
            let mut value = current.unwrap_or(parameter.default);
            ui.push_id(index, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let id = ui.id().with("name");
                    let mut name = ui
                        .data(|data| data.get_temp::<String>(id))
                        .unwrap_or_else(|| parameter.name.clone());
                    let width = (ui.available_width() - 92.0).max(50.0);
                    let field = ui.add(TextEdit::singleline(&mut name).desired_width(width));
                    if field.has_focus() {
                        ui.data_mut(|data| data.insert_temp(id, name.clone()));
                    } else {
                        ui.data_mut(|data| data.remove::<String>(id));
                    }
                    if field.lost_focus() && !name.trim().is_empty() && name != parameter.name {
                        renamed = Some((index, name.trim().to_owned()));
                    }
                    let old = value;
                    match parameter.kind {
                        ParameterKind::Float => {
                            theme::number_field(ui, DragValue::new(&mut value).speed(0.02), 56.0);
                        }
                        ParameterKind::Int => {
                            let field = DragValue::new(&mut value).speed(0.1).max_decimals(0);
                            theme::number_field(ui, field, 56.0);
                            value = value.round();
                        }
                        ParameterKind::Bool | ParameterKind::Trigger => {
                            ui.add_space(18.0);
                            let mut is_on = value != 0.0;
                            let is_trigger = parameter.kind == ParameterKind::Trigger;
                            if is_trigger {
                                if ui.radio(is_on, "").clicked() {
                                    is_on = !is_on;
                                }
                            } else {
                                theme::checkbox(ui, &mut is_on, "", false);
                            }
                            value = f32::from(u8::from(is_on));
                            ui.add_space(6.0);
                        }
                    }
                    if value != old {
                        match live {
                            Some(live) => {
                                let scene = scene.scene_mut();
                                if let Some(entity) = scene.entity(live.object) {
                                    Animators::set_parameter(
                                        scene.world_mut(),
                                        entity,
                                        index,
                                        value,
                                    );
                                }
                            }
                            None => parameter.default = value,
                        }
                    }
                    if theme::icon_button(ui, icons::TRASH, "Delete").clicked() {
                        removed = Some(index);
                    }
                });
            });
        }
        if let Some((index, name)) = renamed {
            let others = self.data.parameters.iter().enumerate();
            let others = others.filter(|(other, _)| *other != index);
            let name = unused_name(&name, others.map(|(_, p)| p.name.as_str()));
            self.data.rename_parameter(index, &name);
        }
        if let Some(index) = removed {
            self.data.parameters.remove(index);
        }
        if self.data.parameters.is_empty() {
            ui.weak("Scripts change parameters, and transitions depend on them.");
        }
        ui.add_space(theme::SPACE);
        ui.menu_button("Add Parameter", |ui| {
            theme::style_menu(ui);
            for (kind, title) in KINDS {
                if theme::menu_item(ui, title, false).clicked() {
                    let names = self.data.parameters.iter().map(|p| p.name.as_str());
                    let name = unused_name(&format!("New {title}"), names);
                    self.data.parameters.push(Parameter {
                        name,
                        kind,
                        default: 0.0,
                    });
                    ui.close();
                }
            }
        });
    }
}

const KINDS: [(ParameterKind, &str); 4] = [
    (ParameterKind::Float, "Float"),
    (ParameterKind::Int, "Int"),
    (ParameterKind::Bool, "Bool"),
    (ParameterKind::Trigger, "Trigger"),
];

/// `name`, or with a number if it is used already.
fn unused_name<'a>(name: &str, used: impl Iterator<Item = &'a str>) -> String {
    let used: Vec<&str> = used.collect();
    if !used.contains(&name) {
        return name.to_owned();
    }
    let mut names = (1..).map(|number| format!("{name} {number}"));
    names
        .find(|name| !used.contains(&name.as_str()))
        .unwrap_or_default()
}
