//! Logging backend. Code logs through the standard `log` macros; the messages
//! go to stderr and to a [`LogBuffer`] that the Console window displays.

use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{self, Write},
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use log::{Level, LevelFilter, Log, Metadata, Record, SetLoggerError};

const DEFAULT_CAPACITY: usize = 1000;

/// Libraries whose informational messages are of no use to users of the engine.
const LIBRARIES: [(&str, LevelFilter); 2] = [
    ("winit", LevelFilter::Warn),
    // Warns about harmless things in files.
    ("symphonia", LevelFilter::Error),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEntry {
    /// Counts all entries since the program started.
    pub number: u64,
    pub level: Level,
    pub target: String,
    pub message: String,
    /// When it was logged last, after the log was created.
    pub time: Duration,
    /// How often it was logged in a row.
    pub count: usize,
}

impl LogEntry {
    pub fn new(level: Level, target: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            number: 0,
            level,
            target: target.into(),
            message: message.into(),
            time: Duration::ZERO,
            count: 1,
        }
    }
}

/// Bounded log history. Clones share the same storage.
#[derive(Clone, Debug)]
pub struct LogBuffer {
    entries: Arc<Mutex<VecDeque<LogEntry>>>,
    next_number: Arc<AtomicU64>,
    created_at: Instant,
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
            next_number: Arc::default(),
            created_at: Instant::now(),
            capacity: capacity.max(1),
        }
    }

    /// An entry that is the same as the last one only increases its count.
    pub fn push(&self, mut entry: LogEntry) {
        entry.time = self.created_at.elapsed();
        let mut entries = self.lock();
        if let Some(last) = entries.back_mut()
            && (last.level, &last.target, &last.message)
                == (entry.level, &entry.target, &entry.message)
        {
            last.count += 1;
            last.time = entry.time;
            return;
        }
        entry.number = self.next_number.fetch_add(1, Ordering::Relaxed);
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

    /// Repeated entries count as often as they were logged.
    pub fn count(&self, filter: impl Fn(&LogEntry) -> bool) -> usize {
        self.lock()
            .iter()
            .filter(|e| filter(e))
            .map(|e| e.count)
            .sum()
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

/// The file that messages are also written to, see [`write_to`].
static FILE: Mutex<Option<File>> = Mutex::new(None);

/// Also writes all further messages to a file, which is replaced. For finished games, whose
/// players do not see any other output.
pub fn write_to(path: &Path) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let file = File::create(path)?;
    *FILE.lock().unwrap_or_else(PoisonError::into_inner) = Some(file);
    Ok(())
}

struct EngineLogger {
    buffer: LogBuffer,
}

impl Log for EngineLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        let library = LIBRARIES
            .iter()
            .find(|(library, _)| metadata.target().starts_with(library));
        let limit = library.map_or(LevelFilter::Trace, |(_, limit)| *limit);
        metadata.level() <= limit.min(log::max_level())
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!(
            "[{}] {}: {}",
            record.level(),
            record.target(),
            record.args()
        );
        eprintln!("{line}");
        if let Some(file) = &mut *FILE.lock().unwrap_or_else(PoisonError::into_inner) {
            // There is no other place to report a full disk to.
            let _ = writeln!(file, "{line}");
        }
        self.buffer.push(LogEntry::new(
            record.level(),
            record.target(),
            record.args().to_string(),
        ));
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
        LogEntry::new(level, "test", message)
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
        assert_eq!((errors.len(), errors[0].message.as_str()), (1, "error"));
        assert_eq!(buffer.last(), Some(errors[0].clone()));
        assert_eq!(buffer.count(|e| e.level == Level::Info), 1);

        buffer.clear();
        assert!(clone.snapshot(|_| true).is_empty());
    }

    #[test]
    fn repeated_entries_are_counted() {
        let buffer = LogBuffer::default();
        for message in ["a", "b", "b", "b", "a"] {
            buffer.push(entry(Level::Info, message));
        }
        buffer.push(entry(Level::Warn, "a"));
        let counts: Vec<_> = buffer.snapshot(|_| true).iter().map(|e| e.count).collect();
        assert_eq!(counts, [1, 3, 1, 1]);
        assert_eq!(buffer.last().unwrap().number, 3);
    }
}
