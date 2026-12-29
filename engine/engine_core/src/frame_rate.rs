use std::{collections::VecDeque, time::Duration};

/// The slowest frames are looked for in this much time.
const HISTORY: Duration = Duration::from_secs(10);

/// The current rate is an average, because single frames differ too much to read.
const CURRENT: Duration = Duration::from_millis(500);

/// How fast a game runs, measured from one of its frames to the next.
#[derive(Clone, Debug, Default)]
pub struct FrameRate {
    /// The newest is last.
    history: VecDeque<Duration>,
    history_time: Duration,
    frames: u64,
    total_time: Duration,
}

/// Numbers about the measured frames. `None` before there are any.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameRateSummary {
    /// Frames per second during the last half second.
    pub current: Option<f64>,
    /// Frames per second since the start or the last reset.
    pub average: Option<f64>,
    /// The rate of the slowest hundredth of the frames of the last ten seconds.
    pub one_percent_low: Option<f64>,
    /// The longest frame of the last ten seconds.
    pub worst: Option<Duration>,
}

impl FrameRate {
    /// Adds the time since the previous frame.
    pub fn record(&mut self, interval: Duration) {
        self.frames += 1;
        self.total_time += interval;
        self.history.push_back(interval);
        self.history_time += interval;
        while self.history_time > HISTORY
            && self.history.len() > 1
            && let Some(oldest) = self.history.pop_front()
        {
            self.history_time -= oldest;
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// The number of frames since the start or the last reset.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// The times of the last frames, the newest first.
    pub fn recent(&self) -> impl Iterator<Item = Duration> {
        self.history.iter().rev().copied()
    }

    /// Looks at all frames of the history, so it should not be called in each one.
    pub fn summary(&self) -> FrameRateSummary {
        let mut time = Duration::ZERO;
        let current = self
            .recent()
            .take_while(|interval| {
                let is_recent = time < CURRENT;
                time += *interval;
                is_recent
            })
            .collect::<Vec<_>>();

        let mut slowest: Vec<_> = self.history.iter().copied().collect();
        slowest.sort_unstable_by(|a, b| b.cmp(a));
        slowest.truncate(self.history.len().div_ceil(100));
        FrameRateSummary {
            current: rate(current.len() as u64, current.iter().sum()),
            average: rate(self.frames, self.total_time),
            one_percent_low: rate(slowest.len() as u64, slowest.iter().sum()),
            worst: slowest.first().copied(),
        }
    }
}

fn rate(frames: u64, time: Duration) -> Option<f64> {
    (frames > 0 && !time.is_zero()).then(|| frames as f64 / time.as_secs_f64())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_known_without_frames() {
        assert_eq!(FrameRate::default().summary(), FrameRateSummary::default());
    }

    #[test]
    fn slow_frames_show_in_the_low_but_hardly_in_the_average() {
        let mut rate = FrameRate::default();
        for frame in 1..=200 {
            let is_slow = frame % 100 == 0;
            rate.record(Duration::from_millis(if is_slow { 50 } else { 10 }));
        }
        let summary = rate.summary();
        // 200 frames in 2.08 seconds.
        assert!((summary.average.unwrap() - 96.15).abs() < 0.01);
        assert!((summary.one_percent_low.unwrap() - 20.0).abs() < 1e-6);
        assert_eq!(summary.worst, Some(Duration::from_millis(50)));
        assert_eq!(rate.recent().next(), Some(Duration::from_millis(50)));
    }

    #[test]
    fn the_current_rate_follows_changes_and_old_frames_are_forgotten() {
        let mut rate = FrameRate::default();
        rate.record(Duration::from_millis(900));
        for _ in 0..100 {
            rate.record(Duration::from_millis(20));
        }
        for _ in 0..200 {
            rate.record(Duration::from_millis(5));
        }
        assert!((rate.summary().current.unwrap() - 200.0).abs() < 1e-6);
        assert_eq!(rate.summary().worst, Some(Duration::from_millis(900)));
        for _ in 0..1000 {
            rate.record(Duration::from_millis(10));
        }
        assert_eq!(rate.summary().worst, Some(Duration::from_millis(10)));
        assert_eq!(rate.frames(), 1301);
        rate.reset();
        assert_eq!(rate.summary(), FrameRateSummary::default());
    }
}
