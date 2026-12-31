//! What the right side shows about the selected state, transition or layer.

use egui::{ComboBox, DragValue, Ui};
use engine_editor::{
    SceneEditor,
    engine_assets::{
        AssetLibrary,
        animation::{
            BlendChild, BlendTree, Condition, ConditionMode, Interruption, Layer, LayerBlending,
            MachineId, Motion, Parameter, ParameterKind, State, StateId, TOP, Transition,
            TransitionSource, TransitionTarget, TreeKind,
        },
    },
    engine_scene::animation::path_below,
    theme::{self, icons, kind},
};

use super::{AnimatorWindow, Selection};
use crate::{
    asset_fields::clip_field,
    reflect_ui::{bool_row, number_row, text_row},
    texture_ui::choice,
};

impl AnimatorWindow {
    pub(super) fn properties(&mut self, ui: &mut Ui, scene: &SceneEditor) {
        self.keep_selection_valid();
        let index = self.layer;
        match self.selection {
            // The inside of a state machine is open.
            Selection::Layer if self.machine != TOP => {
                let layer = &mut self.data.layers[index];
                if let Some(MachineAction::Select(chosen)) = machine(ui, layer, self.machine, false)
                {
                    self.selection = chosen;
                }
            }
            Selection::Layer => {
                layer(ui, &mut self.data.layers[index], index == 0, scene);
            }
            Selection::State(id) => {
                let parameters = self.data.parameters.clone();
                let layer = &mut self.data.layers[index];
                if let Some(chosen) = state(ui, layer, id, &parameters, scene.assets()) {
                    self.selection = chosen;
                }
            }
            Selection::Machine(id) => {
                let layer = &mut self.data.layers[index];
                match machine(ui, layer, id, true) {
                    Some(MachineAction::Open) => self.open_machine(id),
                    Some(MachineAction::Select(chosen)) => self.selection = chosen,
                    None => {}
                }
            }
            Selection::Transition(from, to, number) => {
                self.transition(ui, from, to, number);
            }
        }
    }

    fn transition(
        &mut self,
        ui: &mut Ui,
        from: TransitionSource,
        to: TransitionTarget,
        number: usize,
    ) {
        let parameters = self.data.parameters.clone();
        let layer = &mut self.data.layers[self.layer];
        let title = format!("{} → {}", source_name(layer, from), target_name(layer, to));
        theme::item_header(ui, icons::EXIT, kind::ANIMATION, &title);
        let is_same = |t: &Transition| t.from == from && t.to == to;
        let positions = layer.transitions.iter().enumerate();
        let positions: Vec<usize> = positions
            .filter(|(_, t)| is_same(t))
            .map(|(position, _)| position)
            .collect();
        let Some(position) = positions.get(number).copied() else {
            // The arrow from Entry to the default state.
            ui.weak("It starts with this state.");
            return;
        };
        if positions.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                for index in 0..positions.len() {
                    let text = format!("{}", index + 1);
                    if ui.selectable_label(index == number, text).clicked() {
                        self.selection = Selection::Transition(from, to, index);
                    }
                }
            });
        }
        transition_rows(ui, &mut layer.transitions[position], &parameters);
        ui.add_space(theme::SPACE);
        let is_first = position == 0;
        let mut swap = None;
        ui.horizontal(|ui| {
            if ui.button("Delete").clicked() {
                swap = Some(None);
            }
            // Those that are higher in the list are tried first.
            let hint = "Transitions of a state are tried in their order";
            let button = ui.add_enabled(!is_first, egui::Button::new("Try Earlier"));
            if button.on_hover_text(hint).clicked() {
                let earlier = layer.transitions[..position].iter();
                swap = Some(earlier.rev().position(|t| t.from == from));
                if swap == Some(None) {
                    swap = None;
                }
            }
        });
        match swap {
            Some(None) => self.delete_selection(),
            Some(Some(distance)) => {
                let other = position - 1 - distance;
                layer.transitions.swap(position, other);
                if is_same(&layer.transitions[position]) {
                    self.selection = Selection::Transition(from, to, number.saturating_sub(1));
                }
            }
            None => {}
        }
    }
}

fn source_name(layer: &Layer, source: TransitionSource) -> String {
    match source {
        TransitionSource::Entry => "Entry".to_owned(),
        TransitionSource::Any => "Any State".to_owned(),
        TransitionSource::State(id) => state_name(layer, id),
        TransitionSource::MachineEntry(id) => format!("Entry of {}", machine_name(layer, id)),
        TransitionSource::Machine(id) => format!("Exit of {}", machine_name(layer, id)),
    }
}

fn target_name(layer: &Layer, target: TransitionTarget) -> String {
    match target {
        TransitionTarget::Exit => "Exit".to_owned(),
        TransitionTarget::State(id) => state_name(layer, id),
        TransitionTarget::Machine(id) => machine_name(layer, id),
    }
}

fn state_name(layer: &Layer, id: StateId) -> String {
    layer
        .state(id)
        .map_or_else(String::new, |state| state.name.clone())
}

fn machine_name(layer: &Layer, id: MachineId) -> String {
    layer
        .machine(id)
        .map_or_else(String::new, |machine| machine.name.clone())
}

enum MachineAction {
    Open,
    Select(Selection),
}

fn machine(
    ui: &mut Ui,
    layer: &mut Layer,
    id: MachineId,
    can_be_opened: bool,
) -> Option<MachineAction> {
    let mut action = None;
    let name = machine_name(layer, id);
    theme::item_header(ui, icons::ANIMATOR, kind::ANIMATION, &name);
    if let Some(machine) = layer.machine_mut(id) {
        ui.push_id(("machine", id), |ui| {
            text_row(ui, "Name", &mut machine.name, false)
        });
    }
    if can_be_opened && ui.button("Open").clicked() {
        action = Some(MachineAction::Open);
    }
    theme::group_title(ui, "After Its Exit");
    let chosen = transition_list(ui, layer, TransitionSource::Machine(id));
    match chosen {
        Ok(chosen) => action = chosen.map(MachineAction::Select).or(action),
        Err(()) => {
            ui.weak(
                "It goes on with the entry of what contains it. Right-click the state machine in \
                 the graph to choose something else.",
            );
        }
    }
    action
}

const BLENDINGS: [(LayerBlending, &str); 2] = [
    (LayerBlending::Override, "Override"),
    (LayerBlending::Additive, "Additive"),
];

fn layer(ui: &mut Ui, layer: &mut Layer, is_base: bool, scene: &SceneEditor) {
    theme::item_header(ui, icons::SCENE, kind::ANIMATION, &layer.name.clone());
    text_row(ui, "Name", &mut layer.name, false);
    if is_base {
        ui.weak("The first layer is the base of the others.");
        return;
    }
    number_row(
        ui,
        "Weight",
        &mut layer.weight,
        Some(&(0.0..=1.0)),
        0.01,
        false,
    );
    choice(ui, "Blending", &mut layer.blending, &BLENDINGS);
    theme::group_title(ui, "Mask");
    if layer.mask.is_empty() {
        ui.weak("Without a mask, the layer changes all objects that its clips animate.");
    }
    let mut removed = None;
    for (index, path) in layer.mask.iter().enumerate() {
        ui.horizontal(|ui| {
            if theme::icon_button(ui, icons::TRASH, "Remove").clicked() {
                removed = Some(index);
            }
            let name = if path.is_empty() {
                "(the object itself)"
            } else {
                path
            };
            ui.add(egui::Label::new(name).truncate())
                .on_hover_text(name);
        });
    }
    if let Some(index) = removed {
        layer.mask.remove(index);
    }
    let selected = scene.selection().and_then(|id| {
        let root = scene.animator_of(id)?;
        path_below(scene.scene(), root, id)
    });
    let button = ui.add_enabled(selected.is_some(), egui::Button::new("Add Selected Object"));
    let hint = "The layer only changes this object of the scene and everything below it";
    if button.on_hover_text(hint).clicked()
        && let Some(path) = selected
        && !layer.mask.contains(&path)
    {
        layer.mask.push(path);
    }
}

/// Returns a transition that the user wants to see.
fn state(
    ui: &mut Ui,
    layer: &mut Layer,
    id: StateId,
    parameters: &[Parameter],
    assets: &AssetLibrary,
) -> Option<Selection> {
    let state = layer.state(id)?.clone();
    let mut new = state.clone();
    theme::item_header(ui, icons::CLIP, kind::ANIMATION, &state.name);
    ui.push_id(id, |ui| {
        text_row(ui, "Name", &mut new.name, false);
        text_row(ui, "Tag", &mut new.tag, false);
        motion(ui, &mut new, parameters, assets);
        number_row(ui, "Speed", &mut new.speed, None, 0.01, false);
        let kinds = [ParameterKind::Float];
        parameter_row(
            ui,
            "Multiplier",
            &mut new.speed_parameter,
            parameters,
            &kinds,
            true,
        );
        bool_row(ui, "Write Defaults", &mut new.write_defaults, false);
    });
    if new != state
        && let Some(state) = layer.state_mut(id)
    {
        *state = new;
    }

    theme::group_title(ui, "Transitions");
    transition_list(ui, layer, TransitionSource::State(id)).unwrap_or_else(|()| {
        ui.weak("Right-click the state in the graph to make one.");
        None
    })
}

/// The transitions from one source. Returns the one that the user has clicked, or an error if
/// there are none.
fn transition_list(
    ui: &mut Ui,
    layer: &Layer,
    from: TransitionSource,
) -> Result<Option<Selection>, ()> {
    let mut chosen = None;
    let mut seen: Vec<TransitionTarget> = Vec::new();
    for transition in layer.transitions.iter().filter(|t| t.from == from) {
        let number = seen.iter().filter(|to| **to == transition.to).count();
        seen.push(transition.to);
        let text = format!("→ {}", target_name(layer, transition.to));
        let color = if transition.mute {
            theme::TEXT_WEAK
        } else {
            theme::TEXT
        };
        let row = ui.push_id(seen.len(), |ui| {
            theme::list_row(ui, icons::EXIT, color, &text, 0, false)
        });
        if row.inner.clicked() {
            chosen = Some(Selection::Transition(from, transition.to, number));
        }
    }
    if seen.is_empty() { Err(()) } else { Ok(chosen) }
}

fn motion(ui: &mut Ui, state: &mut State, parameters: &[Parameter], assets: &AssetLibrary) {
    let title = match &state.motion {
        Motion::BlendTree(_) => "Blend Tree",
        _ => "Clip",
    };
    theme::property(ui, "Motion", |ui| {
        ComboBox::from_id_salt("motion")
            .selected_text(title)
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                let is_tree = matches!(state.motion, Motion::BlendTree(_));
                if ui.selectable_label(!is_tree, "Clip").clicked() && is_tree {
                    let first = state.motion.clips().next();
                    state.motion = first.map_or(Motion::None, Motion::Clip);
                }
                if ui.selectable_label(is_tree, "Blend Tree").clicked() && !is_tree {
                    let children = state.motion.clips().map(|clip| BlendChild {
                        clip,
                        ..BlendChild::default()
                    });
                    let first = parameters.iter().find(|p| p.kind == ParameterKind::Float);
                    state.motion = Motion::BlendTree(BlendTree {
                        children: children.collect(),
                        x: first.map_or_else(String::new, |p| p.name.clone()),
                        ..BlendTree::default()
                    });
                }
            });
    });
    if let Motion::BlendTree(tree) = &mut state.motion {
        blend_tree(ui, tree, parameters, assets);
        return;
    }
    let current = state.motion.clips().next().unwrap_or_default();
    theme::property(ui, "Clip", |ui| {
        if let Some(clip) = clip_field(ui, assets, current) {
            state.motion = if clip.is_none() {
                Motion::None
            } else {
                Motion::Clip(clip)
            };
        }
    });
}

const TREE_KINDS: [(TreeKind, &str); 2] = [
    (TreeKind::OneD, "1D (one parameter)"),
    (TreeKind::TwoD, "2D (two parameters)"),
];

fn blend_tree(ui: &mut Ui, tree: &mut BlendTree, parameters: &[Parameter], assets: &AssetLibrary) {
    choice(ui, "Blend Type", &mut tree.kind, &TREE_KINDS);
    let is_2d = tree.kind == TreeKind::TwoD;
    let floats = [ParameterKind::Float];
    let label = if is_2d { "Parameter X" } else { "Parameter" };
    parameter_row(ui, label, &mut tree.x, parameters, &floats, false);
    if is_2d {
        parameter_row(ui, "Parameter Y", &mut tree.y, parameters, &floats, false);
    }
    let mut removed = None;
    for (index, child) in tree.children.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            ui.horizontal(|ui| {
                theme::group_title(ui, &format!("Clip {}", index + 1));
                if theme::icon_button(ui, icons::TRASH, "Remove").clicked() {
                    removed = Some(index);
                }
            });
            theme::property(ui, "Clip", |ui| {
                if let Some(clip) = clip_field(ui, assets, child.clip) {
                    child.clip = clip;
                }
            });
            let [x, y] = &mut child.position;
            if is_2d {
                number_row(ui, "Position X", x, None, 0.02, false);
                number_row(ui, "Position Y", y, None, 0.02, false);
            } else {
                number_row(ui, "Threshold", x, None, 0.02, false);
            }
            number_row(ui, "Speed", &mut child.speed, None, 0.01, false);
        });
    }
    if let Some(index) = removed {
        tree.children.remove(index);
    }
    if ui.button("Add Clip").clicked() {
        // One further than the last one.
        let last = tree.children.iter().map(|child| child.position[0]);
        let next = last.fold(f32::NEG_INFINITY, f32::max) + 1.0;
        tree.children.push(BlendChild {
            position: [if next.is_finite() { next } else { 0.0 }, 0.0],
            ..BlendChild::default()
        });
    }
    ui.add_space(theme::SPACE);
}

/// Lets the user choose a parameter of one of some kinds.
fn parameter_row(
    ui: &mut Ui,
    label: &str,
    name: &mut String,
    parameters: &[Parameter],
    kinds: &[ParameterKind],
    is_optional: bool,
) {
    theme::property(ui, label, |ui| {
        ui.push_id(label, |ui| {
            parameter_box(
                ui,
                name,
                parameters,
                kinds,
                is_optional,
                ui.available_width(),
            );
        });
    });
}

fn parameter_box(
    ui: &mut Ui,
    name: &mut String,
    parameters: &[Parameter],
    kinds: &[ParameterKind],
    is_optional: bool,
    width: f32,
) {
    let is_known = parameters.iter().any(|p| p.name == *name);
    let text = match name.as_str() {
        "" if is_optional => "None".to_owned(),
        "" => "Choose a parameter".to_owned(),
        name if is_known => name.to_owned(),
        name => format!("{name} (missing)"),
    };
    ComboBox::from_id_salt("parameter")
        .selected_text(text)
        .width(width)
        .show_ui(ui, |ui| {
            if is_optional && ui.selectable_label(name.is_empty(), "None").clicked() {
                name.clear();
            }
            let mut is_empty = true;
            for parameter in parameters.iter().filter(|p| kinds.contains(&p.kind)) {
                is_empty = false;
                if ui
                    .selectable_label(parameter.name == *name, &parameter.name)
                    .clicked()
                {
                    name.clone_from(&parameter.name);
                }
            }
            if is_empty {
                ui.weak("Add a parameter on the left first.");
            }
        });
}

const INTERRUPTIONS: [(Interruption, &str); 5] = [
    (Interruption::None, "None"),
    (Interruption::Current, "Current State"),
    (Interruption::Next, "Next State"),
    (Interruption::CurrentThenNext, "Current State, then Next"),
    (Interruption::NextThenCurrent, "Next State, then Current"),
];

const ALL_KINDS: [ParameterKind; 4] = [
    ParameterKind::Float,
    ParameterKind::Int,
    ParameterKind::Bool,
    ParameterKind::Trigger,
];

fn transition_rows(ui: &mut Ui, transition: &mut Transition, parameters: &[Parameter]) {
    if !transition.from.is_instant() {
        bool_row(ui, "Has Exit Time", &mut transition.has_exit_time, false);
        ui.add_enabled_ui(transition.has_exit_time, |ui| {
            let range = Some(&(0.0..=1000.0));
            number_row(
                ui,
                "Exit Time",
                &mut transition.exit_time,
                range,
                0.01,
                false,
            );
        });
        bool_row(ui, "Fixed Duration", &mut transition.fixed_duration, false);
        let label = if transition.fixed_duration {
            "Duration (s)"
        } else {
            "Duration (part)"
        };
        let range = Some(&(0.0..=1000.0));
        number_row(ui, label, &mut transition.duration, range, 0.01, false);
        let range = Some(&(0.0..=1.0));
        number_row(ui, "Offset", &mut transition.offset, range, 0.01, false);
        let interruption = &mut transition.interruption;
        choice(ui, "Interruption", interruption, &INTERRUPTIONS);
        if transition.from == TransitionSource::Any {
            bool_row(ui, "To Itself", &mut transition.to_self, false);
        }
    }
    bool_row(ui, "Mute", &mut transition.mute, false);

    theme::group_title(ui, "Conditions");
    let mut removed = None;
    for (index, condition) in transition.conditions.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            ui.horizontal(|ui| {
                condition_row(ui, condition, parameters);
                if theme::icon_button(ui, icons::TRASH, "Remove").clicked() {
                    removed = Some(index);
                }
            });
        });
    }
    if let Some(index) = removed {
        transition.conditions.remove(index);
    }
    if ui.button("Add Condition").clicked() {
        let parameter = parameters.first();
        transition.conditions.push(Condition {
            parameter: parameter.map_or_else(String::new, |p| p.name.clone()),
            mode: parameter.map_or(ConditionMode::If, |p| modes(p.kind)[0].0),
            threshold: 0.0,
        });
    }
    if !transition.has_exit_time
        && transition.conditions.is_empty()
        && !transition.from.is_instant()
    {
        ui.add_space(theme::SPACE);
        let text = "This transition never happens. It needs a condition or an exit time.";
        theme::note(ui, icons::INSPECTOR, theme::WARNING, text);
    }
}

fn modes(kind: ParameterKind) -> &'static [(ConditionMode, &'static str)] {
    match kind {
        ParameterKind::Float => &[
            (ConditionMode::Greater, "Greater"),
            (ConditionMode::Less, "Less"),
        ],
        ParameterKind::Int => &[
            (ConditionMode::Greater, "Greater"),
            (ConditionMode::Less, "Less"),
            (ConditionMode::Equals, "Equals"),
            (ConditionMode::NotEqual, "Not Equal"),
        ],
        ParameterKind::Bool => &[(ConditionMode::If, "true"), (ConditionMode::IfNot, "false")],
        ParameterKind::Trigger => &[(ConditionMode::If, "is set")],
    }
}

fn condition_row(ui: &mut Ui, condition: &mut Condition, parameters: &[Parameter]) {
    let old = condition.parameter.clone();
    let name = &mut condition.parameter;
    parameter_box(ui, name, parameters, &ALL_KINDS, false, 104.0);
    let found = parameters.iter().find(|p| p.name == condition.parameter);
    let Some(kind) = found.map(|parameter| parameter.kind) else {
        return;
    };
    let modes = modes(kind);
    let current = modes.iter().find(|(mode, _)| *mode == condition.mode);
    if condition.parameter != old && current.is_none() {
        condition.mode = modes[0].0;
    }
    ComboBox::from_id_salt("mode")
        .selected_text(current.map_or("Choose", |(_, name)| name))
        .width(72.0)
        .show_ui(ui, |ui| {
            for (mode, name) in modes {
                ui.selectable_value(&mut condition.mode, *mode, *name);
            }
        });
    if matches!(kind, ParameterKind::Float | ParameterKind::Int) {
        let mut field = DragValue::new(&mut condition.threshold).speed(0.02);
        if kind == ParameterKind::Int {
            field = field.speed(0.1).max_decimals(0);
        }
        theme::number_field(ui, field, 46.0);
        if kind == ParameterKind::Int {
            condition.threshold = condition.threshold.round();
        }
    }
}
