//! Logging backend. Code logs through the standard `log` macros; the messages
//! go to stderr and to a [`LogBuffer`] that the Console window displays.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use log::{Level, LevelFilter, Log, Metadata, Record, SetLoggerError};

const DEFAULT_CAPACITY: usize = 1000;

/// Libraries whose informational messages are of no use to users of the engine.
const LIBRARIES: [&str; 1] = ["winit"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEntry {
    pub level: Level,
    pub target: String,
    pub message: String,
}

/// Bounded log history. Clones share the same storage.
#[derive(Clone, Debug)]
pub struct LogBuffer {
    entries: Arc<Mutex<VecDeque<LogEntry>>>,
    capacity: usize,
}

impl Default for LogBuffer {
    fn default() -> Self {
        Self::with_capacity(DEFAULT_CAPACITY)
    }
}

impl LogBuffer {
    /// Keeps at most `capacity` entries (at least one), dropping the oldest first.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            entries: Arc::default(),
            capacity: capacity.max(1),
        }
    }

    pub fn push(&self, entry: LogEntry) {
        let mut entries = self.lock();
        if entries.len() == self.capacity {
            entries.pop_front();
        }
        entries.push_back(entry);
    }

    pub fn clear(&self) {
        self.lock().clear();
    }

    pub fn last(&self) -> Option<LogEntry> {
        self.lock().back().cloned()
    }

    pub fn count(&self, filter: impl Fn(&LogEntry) -> bool) -> usize {
        self.lock().iter().filter(|e| filter(e)).count()
    }

    /// Copies the entries accepted by `filter`, oldest first.
    ///
    /// Returns copies so that the caller can log while it uses the result.
    pub fn snapshot(&self, filter: impl Fn(&LogEntry) -> bool) -> Vec<LogEntry> {
        self.lock().iter().filter(|e| filter(e)).cloned().collect()
    }

    fn lock(&self) -> MutexGuard<'_, VecDeque<LogEntry>> {
        // Every update leaves the queue valid, so a panic elsewhere is harmless here.
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct EngineLogger {
    buffer: LogBuffer,
}

impl Log for EngineLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        let is_library = LIBRARIES
            .iter()
            .any(|library| metadata.target().starts_with(library));
        let limit = if is_library {
            LevelFilter::Warn
        } else {
            LevelFilter::Trace
        };
        metadata.level() <= limit.min(log::max_level())
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        eprintln!(
            "[{}] {}: {}",
            record.level(),
            record.target(),
            record.args()
        );
        self.buffer.push(LogEntry {
            level: record.level(),
            target: record.target().to_owned(),
            message: record.args().to_string(),
        });
    }

    fn flush(&self) {}
}

/// Installs the global logger. Fails if a logger is already installed.
pub fn init(buffer: LogBuffer, max_level: LevelFilter) -> Result<(), SetLoggerError> {
    // The logger lives until the process ends, hence the leak. This also avoids
    // requiring the `std` feature of `log`.
    log::set_logger(Box::leak(Box::new(EngineLogger { buffer })))?;
    log::set_max_level(max_level);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(level: Level, message: &str) -> LogEntry {
        LogEntry {
            level,
            target: "test".to_owned(),
            message: message.to_owned(),
        }
    }

    #[test]
    fn drops_oldest_entries_when_full() {
        let buffer = LogBuffer::with_capacity(2);
        for message in ["a", "b", "c"] {
            buffer.push(entry(Level::Info, message));
        }
        let messages: Vec<_> = buffer
            .snapshot(|_| true)
            .into_iter()
            .map(|e| e.message)
            .collect();
        assert_eq!(messages, ["b", "c"]);
    }

    #[test]
    fn clones_share_storage_and_snapshot_filters() {
        let buffer = LogBuffer::default();
        let clone = buffer.clone();
        clone.push(entry(Level::Info, "info"));
        clone.push(entry(Level::Error, "error"));

        let errors = buffer.snapshot(|e| e.level == Level::Error);
        assert_eq!(errors, [entry(Level::Error, "error")]);
        assert_eq!(buffer.last(), Some(entry(Level::Error, "error")));
        assert_eq!(buffer.count(|e| e.level == Level::Info), 1);

        buffer.clear();
        assert!(clone.snapshot(|_| true).is_empty());
    }
}
