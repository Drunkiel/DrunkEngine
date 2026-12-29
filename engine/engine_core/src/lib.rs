//! Engine services shared by the editor, its tools and (later) the game runtime.
//!
//! This crate must not depend on any UI or graphics library.

mod frame_rate;
mod frame_stats;
pub mod logging;

pub use frame_rate::{FrameRate, FrameRateSummary};
pub use frame_stats::FrameStats;
pub use logging::LogBuffer;

/// Entry point to engine services. Editor windows receive a shared reference to it.
#[derive(Default)]
pub struct EngineContext {
    log: LogBuffer,
    frame_stats: FrameStats,
}

impl EngineContext {
    pub fn new(log: LogBuffer) -> Self {
        Self {
            log,
            frame_stats: FrameStats::default(),
        }
    }

    pub fn log(&self) -> &LogBuffer {
        &self.log
    }

    pub fn frame_stats(&self) -> &FrameStats {
        &self.frame_stats
    }

    /// Called by the application once per rendered frame.
    pub fn frame_stats_mut(&mut self) -> &mut FrameStats {
        &mut self.frame_stats
    }
}
