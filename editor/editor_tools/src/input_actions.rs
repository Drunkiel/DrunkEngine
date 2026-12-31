//! Edits files with input actions: which actions a game has, and which controls trigger them.

use std::path::PathBuf;

use egui::{
    Align2, Button, Color32, ComboBox, Event, FontId, Key, Panel, PointerButton, Rect, Response,
    ScrollArea, Sense, Ui, pos2, vec2,
};
use engine_editor::{
    EditorContext, EditorWindow, PlayState,
    engine_assets::InputActionsAsset,
    engine_game::key_name,
    engine_input::{
        Action, ActionAsset, ActionKind, ActionMap, Binding, CompositeKind, ControlKind,
        DeviceLayout, INTERACTIONS, PROCESSORS, Parameterized, Template, display_name, key_number,
        layouts, new_guid,
    },
    engine_project::assets,
    theme::{
        self, ROW_HEIGHT,
        icons::{self, Icon},
        kind,
    },
};

use crate::{asset_fields::picker_button, reflect_ui};

/// How often gamepads are read while the user chooses a control.
const LISTEN_INTERVAL: std::time::Duration = std::time::Duration::from_millis(16);

/// What the properties on the right are those of, by position in the open map.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Selection {
    #[default]
    Map,
    Action(usize),
    Binding(usize),
}

/// Edits the file that is selected in the Project window. Changes have an effect only once
/// the user saves them.
#[derive(Default)]
pub struct InputActionsWindow {
    path: PathBuf,
    /// The contents of the file when it was read.
    text: String,
    error: Option<String>,
    saved: ActionAsset,
    asset: ActionAsset,
    map: usize,
    selection: Selection,
    /// The user wants to choose a control by using it.
    is_listening: bool,
}

/// Changes that are made after the lists were drawn.
enum Change {
    AddAction,
    AddBinding(usize),
    AddComposite(usize, CompositeKind),
    Duplicate(Selection),
    Delete(Selection),
}

impl EditorWindow for InputActionsWindow {
    fn toolbar(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let files: Vec<_> = ctx
            .scene()
            .assets()
            .all_input_actions()
            .into_iter()
            .cloned()
            .collect();
        if files.is_empty() {
            return;
        }
        let is_changed = self.asset != self.saved;
        ui.add_enabled_ui(!is_changed, |ui| {
            let current = files.iter().find(|file| file.path == self.path);
            ComboBox::from_id_salt("input_actions_file")
                .selected_text(current.map_or("Choose a file", |file| &file.name))
                .show_ui(ui, |ui| {
                    for file in &files {
                        let is_current = file.path == self.path;
                        if ui.selectable_label(is_current, &file.name).clicked() {
                            self.open(file);
                        }
                    }
                });
        });
        theme::tool_separator(ui);
        ui.add_enabled_ui(is_changed, |ui| {
            if theme::icon_button(ui, icons::RESET, "Revert").clicked() {
                self.asset = self.saved.clone();
                self.selection = Selection::Map;
            }
            if theme::icon_button(ui, icons::SAVE, "Save").clicked() {
                self.save(ctx);
            }
        });
        if is_changed {
            ui.weak("Not saved yet");
        }
    }

    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        self.follow_selection(ctx);
        if self.path.as_os_str().is_empty() {
            let text = "Create a file in the Project window with +, Create Input Actions, or \
                        select one there.";
            theme::empty_state(ui, icons::INPUT, text);
            return;
        }
        if let Some(error) = &self.error {
            theme::empty_state(ui, icons::INPUT, &format!("The file has errors: {error}"));
            return;
        }
        if self.is_listening {
            self.listen(ui, ctx);
        }
        let mut changes = Vec::new();
        Panel::left("input_maps")
            .default_size(150.0)
            .show(ui, |ui| self.maps(ui));
        Panel::right("input_properties")
            .default_size(300.0)
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.properties(ui));
            });
        ScrollArea::vertical()
            .id_salt("input_actions")
            .auto_shrink([false, false])
            .show(ui, |ui| self.actions(ui, &mut changes));
        let has_keys = ctx.is_focused() && !ui.ctx().text_edit_focused() && !self.is_listening;
        if has_keys && ui.input(|input| input.key_pressed(Key::Delete)) {
            changes.push(Change::Delete(self.selection));
        }
        for change in changes {
            self.apply(change);
        }
    }
}

impl InputActionsWindow {
    /// Shows another file once it is selected, but never throws away changes.
    fn follow_selection(&mut self, ctx: &EditorContext<'_>) {
        let assets = ctx.scene().assets();
        let selected = ctx.scene().selected_asset();
        let selected = selected.and_then(|path| assets.input_actions_at(path));
        let has_changes = self.asset != self.saved;
        if has_changes {
            return;
        }
        if let Some(file) = selected
            && file.path != self.path
        {
            self.open(file);
            return;
        }
        match assets.input_actions_at(&self.path) {
            // Another program has changed it.
            Some(file) if file.text != self.text => self.open(file),
            Some(_) => {}
            // It was renamed, deleted, or belongs to another project.
            None => match assets.all_input_actions().first() {
                Some(file) => self.open(file),
                None => *self = Self::default(),
            },
        }
    }

    fn open(&mut self, file: &InputActionsAsset) {
        let is_same = self.path == file.path;
        self.path.clone_from(&file.path);
        self.text.clone_from(&file.text);
        self.is_listening = false;
        match ActionAsset::parse(&file.text) {
            Ok(asset) => {
                self.error = None;
                self.saved = asset.clone();
                self.asset = asset;
            }
            Err(error) => {
                self.error = Some(error);
                self.saved = ActionAsset::default();
                self.asset = ActionAsset::default();
            }
        }
        if !is_same || self.map >= self.asset.maps.len() {
            self.map = 0;
        }
        self.selection = Selection::Map;
    }

    fn save(&mut self, ctx: &mut EditorContext<'_>) {
        let text = self.asset.to_text();
        match assets::write_text(&self.path, &text) {
            Ok(()) => {
                self.saved = self.asset.clone();
                self.text = text;
                ctx.scene_mut().import_changes();
            }
            Err(error) => log::error!("{error}"),
        }
    }

    // Lists

    fn maps(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(theme::title("Action Maps"));
            if theme::icon_button(ui, icons::PLUS, "Add an action map").clicked() {
                let names = self.asset.maps.iter().map(|map| map.name.as_str());
                let name = unused_name("New action map", names);
                self.asset.maps.push(ActionMap::new(&name));
                self.map = self.asset.maps.len() - 1;
                self.selection = Selection::Map;
            }
        });
        let mut deleted = None;
        for (index, map) in self.asset.maps.iter().enumerate() {
            let is_open = index == self.map;
            let is_selected = is_open && self.selection == Selection::Map;
            let icon = (icons::SCENE, theme::TEXT_WEAK);
            let response = row(ui, 0.0, icon, &map.name, is_selected, 0.0);
            if is_open && !is_selected {
                let edge = Rect::from_min_size(response.rect.min, vec2(3.0, ROW_HEIGHT));
                ui.painter().rect_filled(edge, 1.0, theme::ACCENT);
            }
            if response.clicked() || response.secondary_clicked() {
                self.map = index;
                self.selection = Selection::Map;
                self.is_listening = false;
            }
            response.context_menu(|ui| {
                theme::style_menu(ui);
                if theme::menu_entry(ui, icons::TRASH, theme::TEXT, "Delete").clicked() {
                    deleted = Some(index);
                    ui.close();
                }
            });
        }
        if let Some(index) = deleted {
            self.asset.maps.remove(index);
            self.map = self.map.min(self.asset.maps.len().saturating_sub(1));
            self.selection = Selection::Map;
        }
    }

    fn actions(&mut self, ui: &mut Ui, changes: &mut Vec<Change>) {
        let Some(map) = self.asset.maps.get(self.map) else {
            ui.weak("Add an action map first.");
            return;
        };
        ui.horizontal(|ui| {
            ui.add_space(theme::SPACE);
            ui.label(theme::title("Actions"));
            if theme::icon_button(ui, icons::PLUS, "Add an action").clicked() {
                changes.push(Change::AddAction);
            }
        });
        let mut selected = None;
        let mut item = |ui: &mut Ui, indent, text: &str, item: Selection, room| {
            let icon = match item {
                Selection::Binding(index) if map.bindings[index].is_composite => {
                    (icons::LAYOUT, theme::TEXT_WEAK)
                }
                Selection::Binding(_) => (icons::INPUT, theme::TEXT_WEAK),
                _ => (icons::EVENT, kind::INPUT),
            };
            let response = row(ui, indent, icon, text, self.selection == item, room);
            if response.clicked() || response.secondary_clicked() {
                selected = Some(item);
            }
            response.context_menu(|ui| {
                theme::style_menu(ui);
                let is_part = matches!(item, Selection::Binding(index)
                    if map.bindings[index].is_part_of_composite);
                if !is_part
                    && theme::menu_entry(ui, icons::DUPLICATE, theme::TEXT, "Duplicate").clicked()
                {
                    changes.push(Change::Duplicate(item));
                    ui.close();
                }
                if theme::menu_entry(ui, icons::TRASH, theme::TEXT, "Delete").clicked() {
                    changes.push(Change::Delete(item));
                    ui.close();
                }
            });
            response.rect
        };
        let mut added = None;
        for (index, action) in map.actions.iter().enumerate() {
            ui.push_id(index, |ui| {
                let rect = item(ui, 6.0, &action.name, Selection::Action(index), 30.0);
                let button = Rect::from_min_size(
                    pos2(rect.right() - 28.0, rect.top()),
                    vec2(26.0, ROW_HEIGHT),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(button), |ui| {
                    theme::icon_menu(ui, icons::PLUS, "Add a binding", |ui| {
                        if let Some(change) = add_menu(ui, index, action) {
                            added = Some(change);
                            ui.close();
                        }
                    });
                });
                for (index, binding) in map.bindings.iter().enumerate() {
                    if binding.action == action.name {
                        let indent = if binding.is_part_of_composite {
                            40.0
                        } else {
                            24.0
                        };
                        let title = binding_title(binding);
                        item(ui, indent, &title, Selection::Binding(index), 0.0);
                    }
                }
            });
        }
        if map.actions.is_empty() {
            ui.weak("  Add an action, for example Jump.");
        }
        changes.extend(added);
        if let Some(selected) = selected {
            self.selection = selected;
            self.is_listening = false;
        }
    }

    fn apply(&mut self, change: Change) {
        let Some(map) = self.asset.maps.get_mut(self.map) else {
            return;
        };
        match change {
            Change::AddAction => {
                let names = map.actions.iter().map(|action| action.name.as_str());
                let name = unused_name("New action", names);
                map.add_action(&name, ActionKind::Button, "Button");
                map.add_binding(&name, "", "");
                self.selection = Selection::Action(map.actions.len() - 1);
            }
            Change::AddBinding(action) => {
                let name = map.actions[action].name.clone();
                map.add_binding(&name, "", "");
                self.selection = Selection::Binding(map.bindings.len() - 1);
            }
            Change::AddComposite(action, kind) => {
                let name = map.actions[action].name.clone();
                self.selection = Selection::Binding(map.bindings.len());
                map.add_composite(&name, kind);
            }
            Change::Duplicate(Selection::Action(index)) => {
                let mut action = map.actions[index].clone();
                let names = map.actions.iter().map(|action| action.name.as_str());
                let name = unused_name(&action.name, names);
                let old = std::mem::replace(&mut action.name, name.clone());
                action.id = new_guid();
                map.actions.insert(index + 1, action);
                let copies: Vec<_> = map
                    .bindings
                    .iter()
                    .filter(|binding| binding.action == old)
                    .map(|binding| Binding {
                        action: name.clone(),
                        id: new_guid(),
                        ..binding.clone()
                    })
                    .collect();
                map.bindings.extend(copies);
                self.selection = Selection::Action(index + 1);
            }
            Change::Duplicate(Selection::Binding(index)) => {
                let range = map.with_parts(index);
                let copies: Vec<_> = map.bindings[range.clone()]
                    .iter()
                    .map(|binding| Binding {
                        id: new_guid(),
                        ..binding.clone()
                    })
                    .collect();
                map.bindings.splice(range.end..range.end, copies);
                self.selection = Selection::Binding(range.end);
            }
            Change::Delete(Selection::Action(index)) if index < map.actions.len() => {
                let action = map.actions.remove(index);
                map.bindings.retain(|binding| binding.action != action.name);
                self.selection = Selection::Map;
            }
            Change::Delete(Selection::Binding(index)) if index < map.bindings.len() => {
                map.bindings.drain(map.with_parts(index));
                self.selection = Selection::Map;
            }
            // Maps are deleted only with their menu, because they contain so much.
            Change::Duplicate(_) | Change::Delete(_) => {}
        }
    }

    // Properties

    fn properties(&mut self, ui: &mut Ui) {
        let schemes: Vec<_> = self
            .asset
            .control_schemes
            .iter()
            .map(|scheme| (scheme.name.clone(), scheme.binding_group.clone()))
            .collect();
        let Some(map) = self.asset.maps.get_mut(self.map) else {
            return;
        };
        ui.push_id(
            (self.map, format!("{:?}", self.selection)),
            |ui| match self.selection {
                Selection::Map => {
                    ui.label(theme::title("Action Map"));
                    reflect_ui::text_row(ui, "Name", &mut map.name, false);
                }
                Selection::Action(index) => action_properties(ui, map, index),
                Selection::Binding(index) => {
                    binding_properties(ui, map, index, &schemes, &mut self.is_listening);
                }
            },
        );
    }

    // Listening

    /// Whether the selected binding needs a control with a direction, or `None` if it has no
    /// control of its own.
    fn wants_vector(&self) -> Option<bool> {
        let Selection::Binding(index) = self.selection else {
            return None;
        };
        let map = self.asset.maps.get(self.map)?;
        let binding = map.bindings.get(index).filter(|b| !b.is_composite)?;
        Some(wants_vector(map, binding))
    }

    fn listen(&mut self, ui: &Ui, ctx: &mut EditorContext<'_>) {
        ui.ctx().request_repaint_after(LISTEN_INTERVAL);
        let Some(wants_vector) = self.wants_vector() else {
            self.is_listening = false;
            return;
        };
        let mut used = ui.input_mut(|input| {
            let mut used: Vec<String> = Vec::new();
            for event in &input.events {
                match event {
                    Event::Key {
                        key, pressed: true, ..
                    } => used.extend(key_path(key_name(*key))),
                    Event::PointerButton {
                        button,
                        pressed: true,
                        ..
                    } => {
                        let name = match button {
                            PointerButton::Primary => "leftButton",
                            PointerButton::Secondary => "rightButton",
                            PointerButton::Middle => "middleButton",
                            _ => continue,
                        };
                        used.push(format!("<Mouse>/{name}"));
                    }
                    Event::MouseWheel { delta, .. } if delta.y != 0.0 => {
                        let direction = if delta.y > 0.0 { "up" } else { "down" };
                        used.push(format!("<Mouse>/scroll/{direction}"));
                    }
                    _ => {}
                }
            }
            for (is_held, name) in [
                (input.modifiers.shift, "LeftShift"),
                (input.modifiers.ctrl, "LeftControl"),
                (input.modifiers.alt, "LeftAlt"),
            ] {
                if is_held {
                    used.extend(key_path(name));
                }
            }
            // The keys must not do anything else in the editor.
            input
                .events
                .retain(|event| !matches!(event, Event::Key { .. }));
            used
        });
        // A running game reads them itself.
        if ctx.scene().play_state() == PlayState::Stopped {
            used.extend(ctx.scene_mut().scripting_mut().input.listen_to_gamepads());
        }
        if used.iter().any(|path| path == "<Keyboard>/escape") {
            self.is_listening = false;
            return;
        }
        let chosen = used.into_iter().find_map(|path| {
            if !wants_vector {
                return Some(path);
            }
            // The whole stick instead of one of its directions.
            let (stick, _) = path.rsplit_once('/').filter(|(p, _)| p.contains('/'))?;
            Some(stick.to_owned())
        });
        if let Some(path) = chosen
            && let Selection::Binding(index) = self.selection
            && let Some(map) = self.asset.maps.get_mut(self.map)
        {
            set_path(&mut map.bindings[index], path);
            self.is_listening = false;
        }
    }
}

/// The path of a key by its name in `KeyCode`.
fn key_path(name: &str) -> Option<String> {
    let channel = usize::from(key_number(name)?) - 1;
    let layout = layouts::keyboard();
    let control = layout.controls.get(channel)?;
    Some(format!("<Keyboard>/{}", control.name))
}

/// Bindings without a scheme get the one that fits the control.
fn set_path(binding: &mut Binding, path: String) {
    if binding.groups.is_empty() {
        binding.groups = if path.starts_with("<Gamepad>") {
            "Gamepad".to_owned()
        } else {
            "Keyboard&Mouse".to_owned()
        };
    }
    binding.path = path;
}

fn wants_vector(map: &ActionMap, binding: &Binding) -> bool {
    let action = map.action(&binding.action);
    !binding.is_part_of_composite && action.is_some_and(|a| a.expected_control_type == "Vector2")
}

fn add_menu(ui: &mut Ui, index: usize, action: &Action) -> Option<Change> {
    theme::style_menu(ui);
    let mut change = None;
    if theme::menu_item(ui, "Add Binding", false).clicked() {
        change = Some(Change::AddBinding(index));
    }
    for kind in CompositeKind::ALL {
        let fits = match kind {
            CompositeKind::Vector => action.expected_control_type == "Vector2",
            CompositeKind::Axis => action.expected_control_type == "Axis",
            CompositeKind::OneModifier | CompositeKind::TwoModifiers => true,
        };
        let title = format!("Add {} Composite", kind.label());
        if fits && theme::menu_item(ui, &title, false).clicked() {
            change = Some(Change::AddComposite(index, kind));
        }
    }
    change
}

/// A row of a list, with free `room` for a button on the right.
fn row(
    ui: &mut Ui,
    indent: f32,
    (icon, color): (Icon, Color32),
    text: &str,
    is_selected: bool,
    room: f32,
) -> Response {
    let size = vec2(ui.available_width(), ROW_HEIGHT);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::hover());
    let mut clickable = rect;
    clickable.max.x -= room;
    let click = ui.interact(clickable, response.id.with("row"), Sense::click());
    theme::row_background(ui, rect, is_selected, click.hovered());
    let left = rect.left() + theme::SPACE + indent;
    let center = pos2(left + icons::SIZE / 2.0, rect.center().y);
    theme::paint_icon(ui.painter(), center, icon, color);
    ui.painter_at(clickable).text(
        pos2(left + icons::SIZE + 6.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(theme::TEXT_SIZE),
        if is_selected {
            theme::TEXT_STRONG
        } else {
            theme::TEXT
        },
    );
    response = click;
    response.rect = rect;
    response
}

fn binding_title(binding: &Binding) -> String {
    if binding.is_composite {
        return binding.name.clone();
    }
    let control = if binding.path.is_empty() {
        "<No Binding>".to_owned()
    } else {
        display_name(&binding.path, true)
    };
    if binding.is_part_of_composite {
        format!("{}: {control}", reflect_ui::readable(&binding.name))
    } else {
        control
    }
}

/// `name`, or with a number if it is in use.
fn unused_name<'a>(name: &str, used: impl Iterator<Item = &'a str>) -> String {
    let used: Vec<_> = used.collect();
    let mut result = name.to_owned();
    let mut number = 1;
    while used.contains(&result.as_str()) {
        result = format!("{name}{number}");
        number += 1;
    }
    result
}

fn action_properties(ui: &mut Ui, map: &mut ActionMap, index: usize) {
    let Some(action) = map.actions.get_mut(index) else {
        return;
    };
    ui.label(theme::title("Action"));
    let old_name = action.name.clone();
    if reflect_ui::text_row(ui, "Name", &mut action.name, false) {
        for binding in &mut map.bindings {
            if binding.action == old_name {
                binding.action.clone_from(&action.name);
            }
        }
    }
    const KINDS: [(ActionKind, &str); 3] = [
        (ActionKind::Value, "Value"),
        (ActionKind::Button, "Button"),
        (ActionKind::PassThrough, "Pass Through"),
    ];
    let current = KINDS.iter().find(|(kind, _)| *kind == action.kind);
    let current = current.map_or("", |(_, name)| name);
    let names = KINDS.iter().map(|(_, name)| *name);
    if let Some(name) = reflect_ui::choice_row(ui, "Action Type", current, names, false)
        && let Some((kind, _)) = KINDS.iter().find(|(_, own)| *own == name)
    {
        action.kind = *kind;
        if action.kind == ActionKind::Button {
            action.expected_control_type = "Button".to_owned();
        }
    }
    if action.kind != ActionKind::Button {
        const TYPES: [&str; 3] = ["Vector2", "Axis", "Button"];
        let current = action.expected_control_type.as_str();
        let types = TYPES.into_iter();
        if let Some(name) = reflect_ui::choice_row(ui, "Control Type", current, types, false) {
            action.expected_control_type = name.to_owned();
        }
    }
    let is_vector = action.expected_control_type == "Vector2";
    templates(
        ui,
        "Interactions",
        &mut action.interactions,
        &INTERACTIONS,
        is_vector,
    );
    templates(
        ui,
        "Processors",
        &mut action.processors,
        &PROCESSORS,
        is_vector,
    );
}

fn binding_properties(
    ui: &mut Ui,
    map: &mut ActionMap,
    index: usize,
    schemes: &[(String, String)],
    is_listening: &mut bool,
) {
    let Some(binding) = map.bindings.get(index) else {
        return;
    };
    let action = map.action(&binding.action);
    let is_vector_action = action.is_some_and(|a| a.expected_control_type == "Vector2");
    let wants_vector = wants_vector(map, binding);
    let is_vector = is_vector_action && !binding.is_part_of_composite;
    let binding = &mut map.bindings[index];
    if binding.is_composite {
        ui.label(theme::title("Composite"));
        reflect_ui::text_row(ui, "Name", &mut binding.name, false);
        if CompositeKind::from_path(&binding.path) == Some(CompositeKind::Vector) {
            vector_mode(ui, &mut binding.path);
        }
    } else {
        ui.label(theme::title("Binding"));
        let text = if binding.path.is_empty() {
            "Choose a control".to_owned()
        } else {
            display_name(&binding.path, true)
        };
        let mut chosen = None;
        theme::property(ui, "Path", |ui| {
            picker_button(ui, (icons::INPUT, kind::INPUT), &text, |ui, search| {
                chosen = control_list(ui, &binding.path, wants_vector, search);
            });
        });
        theme::property(ui, "", |ui| {
            let title = if *is_listening {
                "Use a control… (Escape cancels)"
            } else {
                "Listen"
            };
            let button = Button::new(title).selected(*is_listening);
            let hint = "Choose the control by pressing it";
            if ui.add(button).on_hover_text(hint).clicked() {
                *is_listening = true;
            }
        });
        if let Some(path) = chosen {
            set_path(binding, path);
        }
        if !schemes.is_empty() {
            theme::property(ui, "Use in", |ui| {
                ui.vertical(|ui| {
                    for (name, group) in schemes {
                        let mut is_member = binding.has_group(group);
                        if theme::checkbox(ui, &mut is_member, name, false).changed() {
                            binding.set_group(group, is_member);
                        }
                    }
                });
            });
        }
    }
    // Interactions of a part would never be used.
    if !binding.is_part_of_composite {
        templates(
            ui,
            "Interactions",
            &mut binding.interactions,
            &INTERACTIONS,
            is_vector,
        );
    }
    templates(
        ui,
        "Processors",
        &mut binding.processors,
        &PROCESSORS,
        is_vector,
    );
}

/// How a composite with four directions combines them, which is a part of its path.
fn vector_mode(ui: &mut Ui, path: &mut String) {
    const MODES: [&str; 3] = ["Digital Normalized", "Digital", "Analog"];
    let mut description = Parameterized::parse_list(path)
        .into_iter()
        .next()
        .unwrap_or_default();
    let mode = description.get("mode").unwrap_or(0.0) as usize;
    let current = MODES.get(mode).copied().unwrap_or(MODES[0]);
    if let Some(name) = reflect_ui::choice_row(ui, "Mode", current, MODES.into_iter(), false) {
        let mode = MODES.iter().position(|mode| *mode == name).unwrap_or(0);
        description.parameters.clear();
        if mode > 0 {
            description
                .parameters
                .push(("mode".to_owned(), mode as f32));
        }
        *path = Parameterized::write_list(&[description]);
    }
}

/// A list of processors or interactions with their parameters.
fn templates(ui: &mut Ui, title: &str, text: &mut String, all: &[Template], is_vector: bool) {
    let mut items = Parameterized::parse_list(text);
    let mut changed = false;
    ui.add_space(theme::SPACE * 2.0);
    ui.horizontal(|ui| {
        ui.label(theme::title(title));
        theme::icon_menu(ui, icons::PLUS, "Add", |ui| {
            for template in all {
                let fits = template
                    .for_vectors
                    .is_none_or(|vector| vector == is_vector);
                if fits && theme::menu_item(ui, template.label, false).clicked() {
                    let parameters = template.parameters.iter();
                    items.push(Parameterized {
                        name: template.name.to_owned(),
                        parameters: parameters
                            .map(|(name, value)| ((*name).to_owned(), *value))
                            .collect(),
                    });
                    changed = true;
                    ui.close();
                }
            }
        });
    });
    let mut removed = None;
    for (index, item) in items.iter_mut().enumerate() {
        ui.push_id((title, index), |ui| {
            let template = all
                .iter()
                .find(|template| template.name.eq_ignore_ascii_case(&item.name));
            ui.horizontal(|ui| {
                ui.label(template.map_or(item.name.as_str(), |template| template.label));
                if ui.button("−").on_hover_text("Remove").clicked() {
                    removed = Some(index);
                }
            });
            let Some(template) = template else {
                ui.weak("The engine does not know this one. It is kept, but has no effect.");
                return;
            };
            for (name, default) in template.parameters {
                let label = format!("    {}", reflect_ui::readable(name));
                let old = item.get(name).unwrap_or(*default);
                let mut value = old;
                if template.switches.contains(name) {
                    let mut is_on = value != 0.0;
                    reflect_ui::bool_row(ui, &label, &mut is_on, false);
                    value = f32::from(u8::from(is_on));
                } else {
                    reflect_ui::number_row(ui, &label, &mut value, None, 0.01, false);
                }
                if value != old {
                    let parameters = &mut item.parameters;
                    parameters.retain(|(own, _)| !own.eq_ignore_ascii_case(name));
                    parameters.push(((*name).to_owned(), value));
                    changed = true;
                }
            }
        });
    }
    if let Some(index) = removed {
        items.remove(index);
        changed = true;
    }
    if changed {
        *text = Parameterized::write_list(&items);
    }
}

/// All controls that fit, with their devices. Returns the path of the one that the user has
/// chosen.
fn control_list(ui: &mut Ui, current: &str, wants_vector: bool, search: &str) -> Option<String> {
    let mut chosen = None;
    ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
        for layout in layouts::all() {
            let paths = control_paths(&layout, wants_vector);
            let found: Vec<_> = paths
                .into_iter()
                .map(|path| (display_name(&path, false), path))
                .filter(|(name, path)| {
                    name.to_lowercase().contains(search) || path.to_lowercase().contains(search)
                })
                .collect();
            if found.is_empty() {
                continue;
            }
            ui.weak(layout.name);
            for (name, path) in found {
                if theme::menu_item(ui, &name, path == current).clicked() {
                    chosen = Some(path);
                    ui.close();
                }
            }
        }
    });
    chosen
}

fn control_paths(layout: &DeviceLayout, wants_vector: bool) -> Vec<String> {
    let mut paths = Vec::new();
    for control in &layout.controls {
        let path = format!("<{}>/{}", layout.name, control.name);
        if wants_vector {
            if control.kind.is_vector() {
                paths.push(path);
            }
        } else if control.kind.is_vector() {
            let parts = ["up", "down", "left", "right", "x", "y"];
            paths.extend(parts.map(|part| format!("{path}/{part}")));
        } else {
            debug_assert!(matches!(
                control.kind,
                ControlKind::Button | ControlKind::Axis
            ));
            paths.push(path);
        }
    }
    if layout.name == "Keyboard" && !wants_vector {
        paths.push("<Keyboard>/anyKey".to_owned());
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window() -> InputActionsWindow {
        InputActionsWindow {
            asset: ActionAsset::template("Test"),
            ..Default::default()
        }
    }

    #[test]
    fn actions_are_changed_with_their_bindings() {
        let mut window = window();
        let count = window.asset.maps[0].bindings.len();
        window.apply(Change::Duplicate(Selection::Action(0)));
        let map = &window.asset.maps[0];
        assert_eq!(map.actions[1].name, "Move1");
        let copies = map.bindings.iter().filter(|b| b.action == "Move1");
        assert_eq!(copies.count(), 11);
        window.apply(Change::Delete(Selection::Action(1)));
        assert_eq!(window.asset.maps[0].bindings.len(), count);

        // A composite is copied and deleted with its parts.
        window.apply(Change::Duplicate(Selection::Binding(0)));
        assert_eq!(window.selection, Selection::Binding(5));
        assert!(window.asset.maps[0].bindings[5].is_composite);
        window.apply(Change::Delete(Selection::Binding(5)));
        assert_eq!(window.asset.maps[0].bindings.len(), count);
        window.apply(Change::AddComposite(2, CompositeKind::OneModifier));
        assert_eq!(window.asset.maps[0].bindings.len(), count + 3);
    }

    #[test]
    fn keys_have_paths() {
        assert_eq!(key_path("Space").as_deref(), Some("<Keyboard>/space"));
        assert_eq!(
            key_path("LeftControl").as_deref(),
            Some("<Keyboard>/leftCtrl")
        );
        assert_eq!(key_path(""), None);
        let gamepad = layouts::gamepad();
        assert!(control_paths(&gamepad, true).contains(&"<Gamepad>/leftStick".to_owned()));
        assert!(control_paths(&gamepad, false).contains(&"<Gamepad>/dpad/up".to_owned()));
    }
}
