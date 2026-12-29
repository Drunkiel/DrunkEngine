use std::collections::{HashMap, HashSet};

use crate::{
    asset::{ActionAsset, ActionKind, ActionMap, Binding, CompositeKind},
    controls::{Reading, split_path},
    devices::{DeviceId, Devices, PRESS_POINT, RELEASE_POINT},
    interactions::{Change, InteractionKind, Interactions, Report},
    processors::{Parameterized, Processor},
};

/// The state of an action in the current frame. Must match `ActionData` in `Native.cs`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct ActionData {
    /// Numbers and buttons use only the first one.
    pub value: [f32; 2],
    pub phase: i32,
    pub flags: i32,
}

impl ActionData {
    pub const ENABLED: i32 = 1;
    pub const PRESSED: i32 = 1 << 1;
    pub const PRESSED_THIS_FRAME: i32 = 1 << 2;
    pub const RELEASED_THIS_FRAME: i32 = 1 << 3;
    pub const PERFORMED_THIS_FRAME: i32 = 1 << 4;

    pub const WAITING: i32 = 0;
    pub const STARTED: i32 = 1;
    pub const PERFORMED: i32 = 2;

    pub fn has(&self, flag: i32) -> bool {
        self.flags & flag != 0
    }
}

/// A change of an action. Must match `ActionEvent` in `Native.cs`.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct ActionEvent {
    /// Seconds since the game started.
    pub time: f64,
    pub start_time: f64,
    /// The position among the actions of all assets.
    pub action: i32,
    /// 1 started, 2 performed, 3 canceled.
    pub phase: i32,
    pub value: [f32; 2],
    /// An [`InteractionKind`].
    pub interaction: i32,
    pub padding: i32,
}

impl ActionEvent {
    pub const STARTED: i32 = 1;
    pub const PERFORMED: i32 = 2;
    pub const CANCELED: i32 = 3;
}

/// The controls that a path of a binding refers to.
#[derive(Clone, Debug, Default)]
struct Sources(Vec<(DeviceId, Reading)>);

/// The values of all devices at one moment.
pub(crate) struct Values<'a> {
    pub devices: &'a Devices,
    /// Replaces the values of some devices.
    pub replaced: &'a [(DeviceId, Vec<f32>)],
    /// Nothing comes after it in this frame.
    pub is_final: bool,
    /// Reads the values of the update before instead.
    pub is_previous: bool,
    pub now: f64,
}

impl Values<'_> {
    fn read(&self, device: DeviceId, reading: Reading) -> [f32; 2] {
        if self.is_previous {
            let device = self.devices.get(device);
            return device.map_or([0.0; 2], |device| reading.value(device.previous()));
        }
        let replaced = self.replaced.iter().find(|(id, _)| *id == device);
        match (replaced, self.devices.get(device)) {
            (Some((_, values)), _) => reading.value(values),
            (None, Some(device)) => reading.value(device.values()),
            (None, None) => [0.0; 2],
        }
    }
}

impl Sources {
    /// All controls of connected devices with this path. An empty path has none.
    fn find(path: &str, devices: &Devices) -> Self {
        let Some((layout, control)) = split_path(path) else {
            return Self::default();
        };
        let found = devices.of_kind(layout).filter_map(|device| {
            let reading = Reading::find(&device.layout, control)?;
            Some((device.id, reading))
        });
        Self(found.collect())
    }

    /// The strongest of the controls.
    fn value(&self, values: &Values<'_>) -> [f32; 2] {
        let all = self
            .0
            .iter()
            .map(|(id, reading)| values.read(*id, *reading));
        strongest(all).unwrap_or_default()
    }

    /// Whether the values are movements since the last frame, which can be the same
    /// several times in a row.
    fn is_relative(path: &str) -> bool {
        path.starts_with("<Mouse>/delta") || path.starts_with("<Mouse>/scroll")
    }
}

fn length([x, y]: [f32; 2]) -> f32 {
    x.hypot(y)
}

fn strongest(values: impl Iterator<Item = [f32; 2]>) -> Option<[f32; 2]> {
    values.reduce(|best, value| {
        if length(value) > length(best) {
            value
        } else {
            best
        }
    })
}

#[derive(Debug)]
struct Part {
    sources: Sources,
    processors: Vec<Processor>,
}

impl Part {
    fn new(binding: &Binding, path: &str, devices: &Devices) -> Self {
        Self {
            sources: Sources::find(path, devices),
            processors: Processor::parse_list(&binding.processors),
        }
    }

    fn value(&self, values: &Values<'_>) -> [f32; 2] {
        process(&self.processors, self.sources.value(values))
    }
}

fn process(processors: &[Processor], value: [f32; 2]) -> [f32; 2] {
    let apply = |value, processor: &Processor| processor.apply(value);
    processors.iter().fold(value, apply)
}

/// How a composite with four directions combines them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VectorMode {
    /// Diagonals are as long as the other directions.
    DigitalNormalized,
    Digital,
    Analog,
}

#[derive(Debug)]
enum Source {
    Control(Sources),
    /// The parts are in the order of [`CompositeKind::parts`]; each can have several
    /// controls.
    Composite(CompositeKind, VectorMode, Vec<Vec<Part>>),
}

#[derive(Debug)]
struct BindingState {
    source: Source,
    processors: Vec<Processor>,
    interactions: Interactions,
    is_relative: bool,
    is_pressed: bool,
}

impl BindingState {
    fn value(&self, values: &Values<'_>) -> [f32; 2] {
        let value = match &self.source {
            Source::Control(sources) => sources.value(values),
            Source::Composite(kind, mode, parts) => {
                let read = |index: usize| {
                    let all = parts[index].iter().map(|part| part.value(values));
                    strongest(all).unwrap_or_default()
                };
                let is_pressed = |index: usize| length(read(index)) >= PRESS_POINT;
                match kind {
                    CompositeKind::Axis => [read(1)[0].abs() - read(0)[0].abs(), 0.0],
                    CompositeKind::Vector => {
                        let amount = |index: usize| {
                            if *mode == VectorMode::Analog {
                                length(read(index))
                            } else {
                                f32::from(u8::from(is_pressed(index)))
                            }
                        };
                        let vector = [amount(3) - amount(2), amount(0) - amount(1)];
                        if *mode == VectorMode::DigitalNormalized {
                            Processor::NormalizeVector.apply(vector)
                        } else {
                            vector
                        }
                    }
                    CompositeKind::OneModifier if is_pressed(0) => read(1),
                    CompositeKind::TwoModifiers if is_pressed(0) && is_pressed(1) => read(2),
                    CompositeKind::OneModifier | CompositeKind::TwoModifiers => [0.0; 2],
                }
            }
        };
        process(&self.processors, value)
    }
}

/// Buttons that were held before an action was enabled do not count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Waiting {
    No,
    /// The action was just enabled. It is not known yet whether something is held.
    Unknown,
    /// Until everything is released.
    Yes,
}

#[derive(Debug)]
struct ActionState {
    kind: ActionKind,
    /// The name of the map and the action.
    name: [String; 2],
    processors: Vec<Processor>,
    bindings: Vec<BindingState>,
    data: ActionData,
    is_enabled: bool,
    waiting: Waiting,
    /// It is not performed again before the control is released.
    is_over: bool,
    started_at: f64,
    /// The binding that decides about the value.
    active: Option<usize>,
    /// The last value that was not zero.
    last_value: [f32; 2],
    interaction: InteractionKind,
}

/// The actions of one asset.
#[derive(Debug)]
pub(crate) struct ActionSet {
    /// The id of the asset.
    pub id: u64,
    pub name: String,
    pub asset: ActionAsset,
    /// The position of the first action among those of all assets.
    pub first: usize,
    actions: Vec<ActionState>,
    /// Paths that replace those of bindings, by the position of the map and the binding.
    overrides: HashMap<(usize, usize), String>,
    /// The devices for which the controls were found.
    version: Option<u64>,
}

impl ActionSet {
    pub fn new(id: u64, name: String, asset: ActionAsset, first: usize) -> Self {
        let mut actions = Vec::new();
        for map in &asset.maps {
            for action in &map.actions {
                actions.push(ActionState {
                    kind: action.kind,
                    name: [map.name.clone(), action.name.clone()],
                    processors: Processor::parse_list(&action.processors),
                    bindings: Vec::new(),
                    data: ActionData::default(),
                    is_enabled: true,
                    waiting: Waiting::Unknown,
                    is_over: false,
                    started_at: 0.0,
                    active: None,
                    last_value: [0.0; 2],
                    interaction: InteractionKind::None,
                });
            }
        }
        Self {
            id,
            name,
            asset,
            first,
            actions,
            overrides: HashMap::new(),
            version: None,
        }
    }

    pub fn len(&self) -> usize {
        self.actions.len()
    }

    pub fn data(&self) -> impl Iterator<Item = ActionData> {
        self.actions.iter().map(|action| action.data)
    }

    /// The state of an action by the names of its map and itself.
    pub fn find(&self, map: &str, action: &str) -> Option<ActionData> {
        let mut actions = self.actions.iter();
        let state = actions.find(|state| state.name == [map, action])?;
        Some(state.data)
    }

    pub fn has_map(&self, name: &str) -> bool {
        self.asset.map(name).is_some()
    }

    pub fn set_enabled(&mut self, action: usize, is_enabled: bool) {
        if let Some(action) = self.actions.get_mut(action)
            && action.is_enabled != is_enabled
        {
            action.is_enabled = is_enabled;
            action.wait_for_release();
        }
    }

    /// Uses another control for a binding, or the one in the file again.
    pub fn set_override(&mut self, map: usize, binding: usize, path: Option<String>) {
        match path {
            Some(path) => self.overrides.insert((map, binding), path),
            None => self.overrides.remove(&(map, binding)),
        };
        self.version = None;
    }

    /// Finds the controls again if devices or bindings have changed.
    fn resolve(&mut self, devices: &Devices) {
        if self.version.replace(devices.version) == Some(devices.version) {
            return;
        }
        let mut states = self.actions.iter_mut();
        let mut unknown = HashSet::new();
        for (map_index, map) in self.asset.maps.iter().enumerate() {
            let path = |index: usize| {
                let replaced = self.overrides.get(&(map_index, index));
                replaced.map_or(map.bindings[index].path.as_str(), String::as_str)
            };
            for binding in &map.bindings {
                if map.action(&binding.action).is_none() {
                    unknown.insert(binding.action.as_str());
                }
            }
            for action in &map.actions {
                let Some(state) = states.next() else {
                    return;
                };
                state.wait_for_release();
                state.active = None;
                state.bindings = bindings(map, &action.name, &action.interactions, devices, path);
            }
        }
        for name in unknown {
            log::warn!("{}: there is no action `{name}` for a binding", self.name);
        }
    }

    pub fn update(&mut self, values: &Values<'_>, events: &mut Vec<ActionEvent>) {
        self.resolve(values.devices);
        for (index, action) in self.actions.iter_mut().enumerate() {
            let index = i32::try_from(self.first + index).unwrap_or(i32::MAX);
            action.update(values, |phase, interaction, start_time, value| {
                events.push(ActionEvent {
                    time: values.now,
                    start_time,
                    action: index,
                    phase,
                    value,
                    interaction: interaction as i32,
                    padding: 0,
                });
            });
        }
    }

    /// Call before the first update of a frame.
    pub fn begin_frame(&mut self) {
        for action in &mut self.actions {
            action.data.flags &= ActionData::ENABLED | ActionData::PRESSED;
        }
    }
}

/// The bindings of an action. `path` has the control for the binding with an index.
fn bindings<'a>(
    map: &ActionMap,
    action: &str,
    interactions: &str,
    devices: &Devices,
    path: impl Fn(usize) -> &'a str,
) -> Vec<BindingState> {
    let mut states = Vec::new();
    for (index, binding) in map.bindings.iter().enumerate() {
        if binding.action != action || binding.is_part_of_composite {
            continue;
        }
        let kind = binding
            .is_composite
            .then(|| CompositeKind::from_path(&binding.path));
        let source = match kind {
            None => Source::Control(Sources::find(path(index), devices)),
            Some(None) => {
                log::warn!("there is no composite `{}` for input", binding.path);
                continue;
            }
            Some(Some(kind)) => {
                let mut parts: Vec<Vec<Part>> = Vec::new();
                parts.resize_with(kind.parts().len(), Vec::new);
                for index in map.with_parts(index).skip(1) {
                    let part = &map.bindings[index];
                    let name = part.name.to_ascii_lowercase();
                    // Unity calls the last part of modifiers `button` in old files.
                    let name = if name == "button" { "binding" } else { &name };
                    if let Some(position) = kind.parts().iter().position(|part| *part == name) {
                        parts[position].push(Part::new(part, path(index), devices));
                    }
                }
                let description = Parameterized::parse_list(&binding.path);
                let mode = description.first().and_then(|d| d.get("mode"));
                let mode = match mode.unwrap_or(0.0) as i32 {
                    1 => VectorMode::Digital,
                    2 => VectorMode::Analog,
                    _ => VectorMode::DigitalNormalized,
                };
                Source::Composite(kind, mode, parts)
            }
        };
        // Those of the binding are more important than those of the action.
        let interactions = format!("{};{interactions}", binding.interactions);
        states.push(BindingState {
            is_relative: matches!(source, Source::Control(_)) && Sources::is_relative(path(index)),
            source,
            processors: Processor::parse_list(&binding.processors),
            interactions: Interactions::parse(&interactions),
            is_pressed: false,
        });
    }
    states
}

impl ActionState {
    fn wait_for_release(&mut self) {
        self.waiting = Waiting::Unknown;
        for binding in &mut self.bindings {
            binding.interactions.reset();
        }
    }

    /// `report` receives the phase, the interaction, when it started, and the value.
    fn update(
        &mut self,
        values: &Values<'_>,
        mut report: impl FnMut(i32, InteractionKind, f64, [f32; 2]),
    ) {
        if !self.is_enabled {
            if self.data.phase != ActionData::WAITING {
                report(
                    ActionEvent::CANCELED,
                    self.interaction,
                    self.started_at,
                    [0.0; 2],
                );
            }
            let released = self.data.has(ActionData::PRESSED);
            self.data = ActionData::default();
            if released {
                self.data.flags = ActionData::RELEASED_THIS_FRAME;
            }
            return;
        }
        self.data.flags |= ActionData::ENABLED;
        if !values.is_final && self.bindings.iter().any(|b| b.is_relative) {
            // A movement must not count twice.
            return;
        }

        let read = |binding: &BindingState| process(&self.processors, binding.value(values));
        let mut current: Vec<[f32; 2]> = self.bindings.iter().map(read).collect();
        let is_held = |values: &[[f32; 2]]| values.iter().any(|v| length(*v) >= RELEASE_POINT);
        if self.waiting == Waiting::Unknown {
            let previous = Values {
                is_previous: true,
                ..*values
            };
            let read = |b: &BindingState| process(&self.processors, b.value(&previous));
            let before: Vec<_> = self.bindings.iter().map(read).collect();
            if is_held(&before) {
                self.waiting = Waiting::Yes;
            } else {
                self.start_interactions(values.now);
            }
        }
        if self.waiting == Waiting::Yes {
            if !is_held(&current) {
                self.start_interactions(values.now);
            } else if self.kind == ActionKind::Button {
                // Sticks and other controls with a value may be used at once.
                current.fill([0.0; 2]);
            }
        }
        let going_on = self
            .bindings
            .iter()
            .position(|binding| binding.interactions.is_active());
        let active = going_on.or_else(|| {
            let mut best = self.active;
            for (index, value) in current.iter().enumerate() {
                if best.is_none_or(|best| length(*value) > length(current[best])) {
                    best = Some(index);
                }
            }
            best
        });
        self.active = active;
        let Some(active) = active else {
            // There are no bindings.
            return;
        };
        let value = current[active];
        let is_nonzero = length(value) > 0.0;
        self.update_pressed(length(value));
        for (index, binding) in self.bindings.iter_mut().enumerate() {
            let limit = if binding.is_pressed {
                RELEASE_POINT
            } else {
                PRESS_POINT
            };
            binding.is_pressed = index == active && length(value) >= limit;
        }
        if is_nonzero {
            self.last_value = value;
        }
        let old_value = std::mem::replace(&mut self.data.value, value);

        let mut reports: Vec<Report> = Vec::new();
        let mut has_interactions = false;
        for (index, binding) in self.bindings.iter_mut().enumerate() {
            if index == active {
                has_interactions = !binding.interactions.is_empty();
                binding
                    .interactions
                    .step(binding.is_pressed, values.now, &mut reports);
            } else {
                // Only remembers that it is not pressed.
                binding
                    .interactions
                    .step(false, values.now, &mut Vec::new());
            }
        }
        if !has_interactions {
            let is_moving = values.is_final && self.bindings[active].is_relative && is_nonzero;
            let changed = old_value != value || is_moving;
            self.default_reports(value, changed, values.now, &mut reports);
        }
        for (change, interaction, started_at) in reports {
            self.interaction = interaction;
            self.started_at = started_at;
            let shown = if is_nonzero || change == Change::Canceled {
                value
            } else if self.kind == ActionKind::PassThrough {
                [0.0; 2]
            } else {
                // A tap is performed when the control is released already.
                self.last_value
            };
            let phase = match change {
                Change::Started => {
                    self.data.phase = ActionData::STARTED;
                    ActionEvent::STARTED
                }
                Change::Performed => {
                    self.data.phase = ActionData::PERFORMED;
                    self.data.flags |= ActionData::PERFORMED_THIS_FRAME;
                    ActionEvent::PERFORMED
                }
                Change::Canceled => {
                    self.data.phase = ActionData::WAITING;
                    ActionEvent::CANCELED
                }
            };
            report(phase, interaction, started_at, shown);
        }
        let is_over = has_interactions && !self.bindings[active].interactions.is_active();
        if is_over || (self.kind == ActionKind::PassThrough && !is_nonzero) {
            self.data.phase = ActionData::WAITING;
        }
    }

    /// Nothing is held any more, so interactions can start.
    fn start_interactions(&mut self, now: f64) {
        self.waiting = Waiting::No;
        for binding in &mut self.bindings {
            binding.interactions.step(false, now, &mut Vec::new());
        }
    }

    fn update_pressed(&mut self, strength: f32) {
        let was_pressed = self.data.has(ActionData::PRESSED);
        let limit = if was_pressed {
            RELEASE_POINT
        } else {
            PRESS_POINT
        };
        let is_pressed = strength >= limit;
        match (was_pressed, is_pressed) {
            (false, true) => {
                self.data.flags |= ActionData::PRESSED | ActionData::PRESSED_THIS_FRAME;
            }
            (true, false) => {
                self.data.flags &= !ActionData::PRESSED;
                self.data.flags |= ActionData::RELEASED_THIS_FRAME;
            }
            _ => {}
        }
    }

    /// What happens without interactions.
    fn default_reports(
        &mut self,
        value: [f32; 2],
        changed: bool,
        now: f64,
        reports: &mut Vec<Report>,
    ) {
        let strength = length(value);
        let is_waiting = self.data.phase == ActionData::WAITING;
        let started_at = if is_waiting { now } else { self.started_at };
        let mut add = |change| reports.push((change, InteractionKind::None, started_at));
        match self.kind {
            ActionKind::PassThrough => {
                if changed {
                    add(Change::Performed);
                }
            }
            ActionKind::Value => {
                if strength == 0.0 {
                    if !is_waiting {
                        add(Change::Canceled);
                    }
                } else if changed {
                    if is_waiting {
                        add(Change::Started);
                    }
                    add(Change::Performed);
                }
            }
            ActionKind::Button => {
                if strength == 0.0 {
                    self.is_over = false;
                }
                if is_waiting {
                    if strength >= PRESS_POINT {
                        add(Change::Started);
                        add(Change::Performed);
                    } else if strength > 0.0 && !self.is_over {
                        add(Change::Started);
                    }
                } else if self.data.phase == ActionData::STARTED {
                    if strength >= PRESS_POINT {
                        add(Change::Performed);
                    } else if strength == 0.0 {
                        add(Change::Canceled);
                    }
                } else if strength < RELEASE_POINT {
                    // Going back to zero slowly does not start it again.
                    self.is_over = strength > 0.0;
                    add(Change::Canceled);
                }
            }
        }
    }
}
