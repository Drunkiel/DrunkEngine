use std::time::{Duration, Instant};

use engine_core::FrameRate;

/// A frame may start this much too early because of a frame rate limit. Waiting is not
/// more exact than this.
const TIMER_PRECISION: Duration = Duration::from_micros(1000);

/// When the frames of a game are due, and how long they take.
#[derive(Default)]
pub struct FrameClock {
    last: Option<Instant>,
    /// When the next frame is due with a frame rate limit.
    next: Option<Instant>,
    pub frame_rate: FrameRate,
}

impl FrameClock {
    /// Call when the game starts or continues, so that the time until now does not count.
    pub fn restart(&mut self) {
        self.last = None;
    }

    /// The time since the last frame if a new one is due. `limit` is in frames per second, or
    /// 0 for none.
    pub fn tick(&mut self, now: Instant, limit: u32) -> Option<Duration> {
        let Some(last) = self.last else {
            self.last = Some(now);
            self.next = None;
            return None;
        };
        if self.time_to_next(now) > TIMER_PRECISION {
            return None;
        }
        self.next = (limit > 0).then(|| {
            let interval = Duration::from_secs(1) / limit;
            // Counted from when the frame was due, so that waiting too long once does
            // not make the game slower.
            let due = self.next.unwrap_or(now) + interval;
            due.max(now)
        });
        let delta = now.duration_since(last);
        self.last = Some(now);
        self.frame_rate.record(delta);
        Some(delta)
    }

    /// How long to wait until the next frame is due.
    pub fn time_to_next(&self, now: Instant) -> Duration {
        self.next
            .map_or(Duration::ZERO, |next| next.saturating_duration_since(now))
    }
}
