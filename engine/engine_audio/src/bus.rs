//! The groups of the mixer: volume and effects for many sounds together.

use std::{
    collections::VecDeque,
    f32::consts::{FRAC_1_SQRT_2, TAU},
};

use engine_project::sections::{Echo, MixerEffects, MixerSettings, Reverb};

/// Quieter than this is silence.
const SILENCE: f32 = -80.0;

type Sample = [f32; 2];

/// A group while it is used.
#[derive(Debug, Default)]
pub struct Bus {
    pub name: String,
    pub parent: Option<usize>,
    /// Whether sounds go into it directly, and what it sends on. Others may have "Solo".
    pub takes_sounds: bool,
    is_audible: bool,
    volume: f32,
    used_volume: f32,
    effects: MixerEffects,
    low_pass: Filter,
    high_pass: Filter,
    echo: VecDeque<Sample>,
    room: Room,
    pub samples: Vec<Sample>,
    /// The highest samples lately, for the picture in the editor.
    pub level: Sample,
}

/// Changes groups to new settings. Those that stay keep their echo.
pub fn update(buses: &mut Vec<Bus>, settings: &MixerSettings) {
    buses.truncate(settings.groups.len().max(1));
    while buses.len() < settings.groups.len().max(1) {
        buses.push(Bus {
            used_volume: 1.0,
            ..Default::default()
        });
    }
    let has_solo = settings.groups.iter().any(|group| group.solo);
    for (index, group) in settings.groups.iter().enumerate() {
        let parent = settings.parent_of(index);
        let is_solo = !has_solo || group.solo || parent.is_some_and(|p| buses[p].takes_sounds);
        let bus = &mut buses[index];
        bus.name.clone_from(&group.name);
        (bus.parent, bus.takes_sounds, bus.is_audible) = (parent, is_solo, !group.mute);
        bus.volume = if group.volume <= SILENCE {
            0.0
        } else {
            10_f32.powf(group.volume.min(20.0) / 20.0)
        };
        bus.effects = group.effects;
    }
    if settings.groups.is_empty() {
        buses[0] = Bus {
            takes_sounds: true,
            is_audible: true,
            volume: 1.0,
            used_volume: 1.0,
            ..Default::default()
        };
    }
}

impl Bus {
    pub fn begin(&mut self, count: usize) {
        self.samples.clear();
        self.samples.resize(count, [0.0; 2]);
    }

    /// Applies the effects and the volume to the samples.
    pub fn process(&mut self, rate: u32) {
        let rate = rate.max(1) as f32;
        let effects = self.effects;
        let limit = rate * 0.45;
        if let Some(frequency) = effects.low_pass {
            let parts = Filter::parts(frequency.clamp(10.0, limit), rate, false);
            self.low_pass.run(&mut self.samples, parts);
        }
        if let Some(frequency) = effects.high_pass {
            let parts = Filter::parts(frequency.clamp(10.0, limit), rate, true);
            self.high_pass.run(&mut self.samples, parts);
        }
        match effects.echo {
            Some(echo) => self.echo(echo, rate),
            None => self.echo.clear(),
        }
        if let Some(reverb) = effects.reverb {
            self.room.run(&mut self.samples, reverb, rate);
        } else {
            self.room = Room::default();
        }
        let volume = if self.is_audible { self.volume } else { 0.0 };
        let step = (volume - self.used_volume) / self.samples.len().max(1) as f32;
        let mut highest = [0.0_f32; 2];
        for sample in &mut self.samples {
            self.used_volume += step;
            for ear in 0..2 {
                sample[ear] *= self.used_volume;
                highest[ear] = highest[ear].max(sample[ear].abs());
            }
        }
        self.used_volume = volume;
        // Falls to a tenth in about half a second.
        let fall = 0.01_f32.powf(self.samples.len() as f32 / rate);
        for ear in 0..2 {
            self.level[ear] = highest[ear].max(self.level[ear] * fall);
        }
    }

    fn echo(&mut self, echo: Echo, rate: f32) {
        let length = (echo.delay.clamp(0.01, 2.0) * rate) as usize;
        self.echo.resize(length.max(1), [0.0; 2]);
        let (decay, amount) = (echo.decay.clamp(0.0, 0.95), echo.amount.clamp(0.0, 1.0));
        for sample in &mut self.samples {
            let old = self.echo.pop_front().unwrap_or_default();
            let new = [0, 1].map(|ear| sample[ear] + old[ear] * decay);
            self.echo.push_back(new);
            for ear in 0..2 {
                sample[ear] += old[ear] * amount;
            }
        }
    }
}

/// Removes tones above or below a frequency.
#[derive(Debug, Default)]
struct Filter([[f32; 2]; 2]);

impl Filter {
    /// The numbers of a Butterworth filter: three for the input and two for the output.
    fn parts(frequency: f32, rate: f32, is_high_pass: bool) -> [f32; 5] {
        let (sin, cos) = (TAU * frequency / rate).sin_cos();
        let alpha = sin * FRAC_1_SQRT_2;
        let middle = if is_high_pass { -1.0 - cos } else { 1.0 - cos };
        let side = middle.abs() / 2.0;
        [side, middle, side, -2.0 * cos, 1.0 - alpha].map(|part| part / (1.0 + alpha))
    }

    fn run(&mut self, samples: &mut [Sample], [b0, b1, b2, a1, a2]: [f32; 5]) {
        for sample in samples {
            for (value, state) in sample.iter_mut().zip(&mut self.0) {
                let output = b0 * *value + state[0];
                state[0] = b1 * *value - a1 * output + state[1];
                state[1] = b2 * *value - a2 * output;
                *value = output;
            }
        }
    }
}

/// The echoes of a room, as in the reverb of Schroeder: delays next to each other, and
/// others that make them denser.
#[derive(Debug, Default)]
struct Room {
    combs: [[Delay; 4]; 2],
    passes: [[Delay; 2]; 2],
}

#[derive(Debug, Default)]
struct Delay {
    samples: Vec<f32>,
    index: usize,
    /// Walls take away high tones first.
    dull: f32,
}

impl Delay {
    fn step(&mut self, new: impl FnOnce(f32, &mut f32) -> f32) -> f32 {
        let old = self.samples[self.index];
        self.samples[self.index] = new(old, &mut self.dull);
        self.index = (self.index + 1) % self.samples.len();
        old
    }
}

impl Room {
    /// In seconds.
    const COMBS: [f32; 4] = [0.0297, 0.0371, 0.0411, 0.0437];
    const PASSES: [f32; 2] = [0.005, 0.0017];
    /// The other ear hears a room of another shape.
    const OTHER_EAR: f32 = 0.0005;

    fn run(&mut self, samples: &mut [Sample], reverb: Reverb, rate: f32) {
        for ear in 0..2 {
            let more = Self::OTHER_EAR * ear as f32;
            let combs = self.combs[ear].iter_mut().zip(Self::COMBS);
            for (delay, length) in combs.chain(self.passes[ear].iter_mut().zip(Self::PASSES)) {
                let length = ((length + more) * rate) as usize + 1;
                if delay.samples.len() != length {
                    delay.samples = vec![0.0; length];
                    delay.index = 0;
                }
            }
        }
        let back = 0.7 + 0.28 * reverb.size.clamp(0.0, 1.0);
        let amount = reverb.amount.clamp(0.0, 1.0);
        for sample in samples {
            let input = (sample[0] + sample[1]) * 0.12;
            for ear in 0..2 {
                let mut sum = 0.0;
                for comb in &mut self.combs[ear] {
                    sum += comb.step(|old, dull| {
                        *dull = old * 0.75 + *dull * 0.25;
                        input + *dull * back
                    });
                }
                for pass in &mut self.passes[ear] {
                    let input = sum;
                    let old = pass.step(|old, _| input + old * 0.5);
                    sum = old * 0.75 - input * 0.5;
                }
                sample[ear] += sum * amount;
            }
        }
    }
}
