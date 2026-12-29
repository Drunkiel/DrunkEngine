use crate::processors::Parameterized;

/// A pattern in time that performs an action. The numbers are known to C#, see
/// `InputAction.cs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum InteractionKind {
    None = 0,
    Hold = 1,
    Tap = 2,
    MultiTap = 3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Pattern {
    Hold { duration: f64 },
    Tap { duration: f64 },
    MultiTap { count: u32, time: f64, delay: f64 },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Waiting,
    Started,
    /// Performed, while the control is still held.
    Performed,
    /// Over until the control is released.
    Blocked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Started,
    Performed,
    Canceled,
}

/// One interaction and how far it is.
#[derive(Clone, Copy, Debug)]
struct State {
    pattern: Pattern,
    phase: Phase,
    /// When it started, or for several taps, when the control was pressed or released last.
    since: f64,
    taps: u32,
    was_pressed: bool,
    /// It was performed while another one was still going on.
    is_pending: bool,
}

impl State {
    fn new(description: &Parameterized) -> Option<Self> {
        // Unity writes 0 for the default.
        let get = |name: &str, default: f32| {
            let value = description.get(name).filter(|value| *value > 0.0);
            f64::from(value.unwrap_or(default))
        };
        let pattern = match description.name.to_ascii_lowercase().as_str() {
            "hold" => Pattern::Hold {
                duration: get("duration", 0.4),
            },
            "tap" => Pattern::Tap {
                duration: get("duration", 0.2),
            },
            "multitap" => {
                let time = get("tapTime", 0.2);
                Pattern::MultiTap {
                    count: (get("tapCount", 2.0) as u32).max(2),
                    time,
                    delay: get("tapDelay", 0.75).max(time),
                }
            }
            _ => return None,
        };
        Some(Self {
            pattern,
            phase: Phase::Waiting,
            since: 0.0,
            taps: 0,
            was_pressed: false,
            is_pending: false,
        })
    }

    fn kind(&self) -> InteractionKind {
        match self.pattern {
            Pattern::Hold { .. } => InteractionKind::Hold,
            Pattern::Tap { .. } => InteractionKind::Tap,
            Pattern::MultiTap { .. } => InteractionKind::MultiTap,
        }
    }

    fn step(&mut self, is_pressed: bool, now: f64) -> Option<Change> {
        let was_pressed = std::mem::replace(&mut self.was_pressed, is_pressed);
        let is_new = is_pressed && !was_pressed;
        let elapsed = now - self.since;
        if self.phase == Phase::Blocked {
            if !is_pressed {
                self.phase = Phase::Waiting;
            }
            return None;
        }
        if self.phase == Phase::Waiting {
            if !is_new {
                return None;
            }
            self.phase = Phase::Started;
            self.since = now;
            self.taps = 0;
            return Some(Change::Started);
        }
        let blocked = if is_pressed {
            Phase::Blocked
        } else {
            Phase::Waiting
        };
        match self.pattern {
            Pattern::Hold { duration } => {
                if self.phase == Phase::Started && elapsed >= duration && is_pressed {
                    self.end(Phase::Performed, Change::Performed)
                } else if !is_pressed {
                    self.end(Phase::Waiting, Change::Canceled)
                } else {
                    None
                }
            }
            Pattern::Tap { duration } => {
                if elapsed > duration {
                    self.end(blocked, Change::Canceled)
                } else if !is_pressed {
                    self.end(Phase::Waiting, Change::Performed)
                } else {
                    None
                }
            }
            Pattern::MultiTap { count, time, delay } => {
                let limit = if was_pressed { time } else { delay };
                if elapsed > limit {
                    return self.end(blocked, Change::Canceled);
                }
                if is_pressed != was_pressed {
                    self.since = now;
                    if !is_pressed {
                        self.taps += 1;
                        if self.taps >= count {
                            self.phase = Phase::Waiting;
                            return Some(Change::Performed);
                        }
                    }
                }
                None
            }
        }
    }

    fn end(&mut self, phase: Phase, change: Change) -> Option<Change> {
        self.phase = phase;
        Some(change)
    }

    fn reset(&mut self) {
        self.phase = if self.was_pressed {
            Phase::Blocked
        } else {
            Phase::Waiting
        };
        self.is_pending = false;
    }
}

/// The interactions of a binding. Earlier ones are more important: a later one can only
/// perform the action once those before it have failed.
#[derive(Clone, Debug, Default)]
pub(crate) struct Interactions {
    states: Vec<State>,
    current: Option<usize>,
}

/// What an interaction did to the action.
pub(crate) type Report = (Change, InteractionKind, f64);

impl Interactions {
    /// `text` is a list as in [`Parameterized`]. Reports what is unknown.
    pub fn parse(text: &str) -> Self {
        let states = Parameterized::parse_list(text)
            .iter()
            .filter_map(|description| {
                let state = State::new(description);
                // This one is what happens without interactions, too.
                if state.is_none() && !description.name.eq_ignore_ascii_case("press") {
                    log::warn!("there is no input interaction `{}`", description.name);
                }
                state
            })
            .collect();
        Self {
            states,
            current: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }

    /// Whether something has started that is not over yet.
    pub fn is_active(&self) -> bool {
        self.current.is_some()
    }

    /// Reports changes in the order in which they happened.
    pub fn step(&mut self, is_pressed: bool, now: f64, reports: &mut Vec<Report>) {
        let changes: Vec<_> = self
            .states
            .iter_mut()
            .map(|state| state.step(is_pressed, now))
            .collect();
        for (state, change) in self.states.iter_mut().zip(&changes) {
            match change {
                Some(Change::Performed) => state.is_pending = true,
                Some(Change::Started | Change::Canceled) => state.is_pending = false,
                None => {}
            }
        }
        loop {
            let Some(current) = self.current else {
                // The first one that can take over.
                let next = self
                    .states
                    .iter()
                    .position(|state| state.phase == Phase::Started || state.is_pending);
                let Some(next) = next else {
                    return;
                };
                self.current = Some(next);
                let state = &self.states[next];
                reports.push((Change::Started, state.kind(), state.since));
                continue;
            };
            let kind = self.states[current].kind();
            let since = self.states[current].since;
            if std::mem::take(&mut self.states[current].is_pending) {
                reports.push((Change::Performed, kind, since));
                for (index, state) in self.states.iter_mut().enumerate() {
                    if index != current {
                        state.reset();
                    }
                }
            }
            match self.states[current].phase {
                // Going on, or held after it was performed.
                Phase::Started | Phase::Performed => return,
                Phase::Waiting | Phase::Blocked => {
                    self.current = None;
                    if changes[current] == Some(Change::Canceled) {
                        reports.push((Change::Canceled, kind, since));
                    }
                }
            }
        }
    }

    /// Forgets everything. Controls that are held have to be released first.
    pub fn reset(&mut self) {
        self.current = None;
        for state in &mut self.states {
            state.was_pressed = true;
            state.reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `presses` are times at which the control is pressed and released in turn.
    fn run(text: &str, presses: &[f64], end: f64) -> Vec<(Change, InteractionKind)> {
        let mut interactions = Interactions::parse(text);
        let mut reports = Vec::new();
        let steps = (end / 0.01).round() as u32;
        for step in 0..=steps {
            let now = f64::from(step) * 0.01;
            let changes = presses.iter().filter(|time| **time <= now + 1e-9).count();
            interactions.step(changes % 2 == 1, now, &mut reports);
        }
        reports
            .iter()
            .map(|(change, kind, _)| (*change, *kind))
            .collect()
    }

    use Change::{Canceled, Performed, Started};
    use InteractionKind::{Hold, MultiTap, Tap};

    #[test]
    fn hold_needs_time() {
        let started = (Started, Hold);
        assert_eq!(run("Hold", &[0.1, 0.3], 1.0), [started, (Canceled, Hold)]);
        assert_eq!(run("Hold", &[0.1], 1.0), [started, (Performed, Hold)]);
        assert_eq!(
            run("Hold(duration=1)", &[0.1, 1.5, 1.6, 1.8], 2.0),
            [
                started,
                (Performed, Hold),
                (Canceled, Hold),
                started,
                (Canceled, Hold)
            ]
        );
    }

    #[test]
    fn taps_are_short() {
        assert_eq!(
            run("Tap", &[0.1, 0.2], 1.0),
            [(Started, Tap), (Performed, Tap)]
        );
        assert_eq!(
            run("Tap", &[0.1, 0.9], 1.0),
            [(Started, Tap), (Canceled, Tap)]
        );
        assert_eq!(
            run("MultiTap", &[0.1, 0.2, 0.4, 0.5], 1.0),
            [(Started, MultiTap), (Performed, MultiTap)]
        );
        // Too long between the taps.
        assert_eq!(
            run("MultiTap", &[0.1, 0.2], 2.0),
            [(Started, MultiTap), (Canceled, MultiTap)]
        );
    }

    #[test]
    fn later_interactions_wait_for_earlier_ones() {
        assert_eq!(
            run("Tap;Hold", &[0.1, 0.2], 1.0),
            [(Started, Tap), (Performed, Tap)]
        );
        assert_eq!(
            run("Tap;Hold", &[0.1], 1.0),
            [
                (Started, Tap),
                (Canceled, Tap),
                (Started, Hold),
                (Performed, Hold)
            ]
        );
        // A single click counts only once it cannot become a double click any more.
        assert_eq!(
            run("MultiTap;Tap", &[0.1, 0.2], 2.0),
            [
                (Started, MultiTap),
                (Canceled, MultiTap),
                (Started, Tap),
                (Performed, Tap)
            ]
        );
        assert_eq!(
            run("MultiTap;Tap", &[0.1, 0.2, 0.3, 0.4], 2.0),
            [(Started, MultiTap), (Performed, MultiTap)]
        );
    }
}
