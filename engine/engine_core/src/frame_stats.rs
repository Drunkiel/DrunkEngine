use std::{collections::VecDeque, time::Duration};

const HISTORY: usize = 120;

/// CPU time spent on recent frames.
///
/// The editor only redraws when something changes, so this measures the work
/// done per frame rather than frames per second.
#[derive(Debug, Default)]
pub struct FrameStats {
    frame_count: u64,
    history: VecDeque<Duration>,
}

impl FrameStats {
    pub fn record(&mut self, cpu_time: Duration) {
        self.frame_count += 1;
        if self.history.len() == HISTORY {
            self.history.pop_front();
        }
        self.history.push_back(cpu_time);
    }

    pub fn frame_count(&self) -> u64 {
        self.frame_count
    }

    pub fn last(&self) -> Option<Duration> {
        self.history.back().copied()
    }

    pub fn average(&self) -> Option<Duration> {
        let count = u32::try_from(self.history.len()).ok().filter(|n| *n > 0)?;
        Some(self.history.iter().sum::<Duration>() / count)
    }

    pub fn worst(&self) -> Option<Duration> {
        self.history.iter().max().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_stats_have_no_values() {
        let stats = FrameStats::default();
        assert_eq!(stats.last(), None);
        assert_eq!(stats.average(), None);
        assert_eq!(stats.worst(), None);
    }

    #[test]
    fn computes_values_over_recent_history() {
        let mut stats = FrameStats::default();
        stats.record(Duration::from_millis(1000));
        for _ in 0..HISTORY - 1 {
            stats.record(Duration::from_millis(2));
        }
        assert_eq!(stats.worst(), Some(Duration::from_millis(1000)));

        // One more frame pushes the slow one out of the history.
        stats.record(Duration::from_millis(2));
        assert_eq!(stats.worst(), Some(Duration::from_millis(2)));
        assert_eq!(stats.average(), Some(Duration::from_millis(2)));
        assert_eq!(stats.frame_count(), HISTORY as u64 + 1);
    }
}
