//! Persistent JSONL transcription history compatible with Python WhisperKey (`~/.whisperkey/history.jsonl`).

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crossbeam_channel::{bounded, unbounded, Sender};
use serde::{Deserialize, Serialize};

/// Default number of history entries returned by [`HistoryStore::get_entries`] and `get_history`.
pub const DEFAULT_LIMIT: usize = 100;

/// Maximum number of non-empty lines retained in `history.jsonl` after trimming.
pub const MAX_ENTRIES: usize = 500;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A single persisted dictation entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub timestamp: String,
    pub text: String,
}

/// Returns `<base_dir>/.whisperkey/history.jsonl`.
pub fn history_path_in(base_dir: &Path) -> PathBuf {
    base_dir.join(".whisperkey").join("history.jsonl")
}

/// Returns the default home base directory (`USERPROFILE` or `HOME`, matching `resolver.rs`).
pub fn default_history_base_dir() -> PathBuf {
    crate::resolver::default_home_dir()
}

/// Converts days since `1970-01-01` into proleptic Gregorian `(year, month, day)`.
/// Uses Howard Hinnant's `civil_from_days` algorithm.
fn civil_from_days(days_since_unix_epoch: i64) -> (i32, u32, u32) {
    let z = days_since_unix_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);
    (year as i32, month as u32, day as u32)
}

/// Formats a [`SystemTime`] as UTC ISO-8601 with microsecond precision and `+00:00` offset
/// (matching Python's `datetime.now(timezone.utc).isoformat()`).
pub fn format_utc_iso8601(time: SystemTime) -> String {
    let dur = time.duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO);
    let total_secs = dur.as_secs();
    let micros = dur.subsec_micros();
    let days = (total_secs / 86_400) as i64;
    let rem_secs = (total_secs % 86_400) as u32;
    let hour = rem_secs / 3600;
    let minute = (rem_secs % 3600) / 60;
    let second = rem_secs % 60;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{micros:06}+00:00"
    )
}

/// Synchronous JSONL history file store rooted at an injectable base directory.
#[derive(Debug, Clone)]
pub struct HistoryStore {
    path: PathBuf,
}

impl HistoryStore {
    /// Creates a [`HistoryStore`] pointing to `<base_dir>/.whisperkey/history.jsonl`.
    pub fn new(base_dir: impl AsRef<Path>) -> Self {
        Self {
            path: history_path_in(base_dir.as_ref()),
        }
    }

    /// Creates a [`HistoryStore`] under the user's home directory.
    pub fn default_store() -> Self {
        Self::new(default_history_base_dir())
    }

    /// Returns the path to `history.jsonl`.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Appends a stripped entry with UTC ISO-8601 timestamp, then trims to [`MAX_ENTRIES`].
    /// Returns `Ok(false)` without creating/modifying the file when `text` is empty or whitespace.
    pub fn add_entry(&self, text: &str) -> std::io::Result<bool> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(false);
        }

        let parent = self.path.parent().ok_or_else(|| {
            std::io::Error::new(
                ErrorKind::InvalidInput,
                format!("history path '{}' has no parent directory", self.path.display()),
            )
        })?;
        fs::create_dir_all(parent)?;

        let entry = HistoryEntry {
            timestamp: format_utc_iso8601(SystemTime::now()),
            text: trimmed.to_string(),
        };
        let serialized = serde_json::to_string(&entry).map_err(std::io::Error::other)?;

        {
            let mut file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.path)?;
            writeln!(file, "{serialized}")?;
            file.flush()?;
        }

        self.trim_to(MAX_ENTRIES)?;
        Ok(true)
    }

    /// Atomically trims `history.jsonl` to the last `max_entries` non-empty lines.
    pub fn trim_to(&self, max_entries: usize) -> std::io::Result<()> {
        if !self.path.exists() {
            return Ok(());
        }

        let lines: Vec<String> = {
            let file = File::open(&self.path)?;
            let reader = BufReader::new(file);
            let mut collected = Vec::new();
            for line in reader.lines() {
                let line = line?;
                if !line.trim().is_empty() {
                    collected.push(line);
                }
            }
            collected
        };

        if lines.len() <= max_entries {
            return Ok(());
        }

        let keep = &lines[lines.len() - max_entries..];
        let parent = self.path.parent().ok_or_else(|| {
            std::io::Error::new(
                ErrorKind::InvalidInput,
                format!("history path '{}' has no parent directory", self.path.display()),
            )
        })?;
        let file_name = self
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("history.jsonl");
        let pid = std::process::id();
        let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp_path = parent.join(format!("{file_name}.tmp-{pid}-{seq}"));

        let write_res = (|| -> std::io::Result<()> {
            let mut tmp_file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp_path)?;
            for line in keep {
                writeln!(tmp_file, "{line}")?;
            }
            tmp_file.flush()?;
            tmp_file.sync_all()?;
            drop(tmp_file);
            fs::rename(&tmp_path, &self.path)?;
            Ok(())
        })();

        if let Err(err) = write_res {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
        Ok(())
    }

    /// Returns up to `limit` (default [`DEFAULT_LIMIT`]) valid entries in newest-first order.
    pub fn get_entries(&self, limit: Option<usize>) -> Vec<HistoryEntry> {
        let limit = limit.unwrap_or(DEFAULT_LIMIT);
        if limit == 0 || !self.path.exists() {
            return Vec::new();
        }

        let file = match File::open(&self.path) {
            Ok(f) => f,
            Err(err) => {
                eprintln!(
                    "[whisperkey] failed to open history file '{}': {err}",
                    self.path.display()
                );
                return Vec::new();
            }
        };

        let reader = BufReader::new(file);
        let mut entries = Vec::new();
        for line_res in reader.lines() {
            let line = match line_res {
                Ok(l) => l,
                Err(err) => {
                    eprintln!(
                        "[whisperkey] failed reading history file '{}': {err}",
                        self.path.display()
                    );
                    return Vec::new();
                }
            };
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(entry) = serde_json::from_str::<HistoryEntry>(trimmed) {
                entries.push(entry);
            }
        }

        let start = entries.len().saturating_sub(limit);
        let mut tail = entries.split_off(start);
        tail.reverse();
        tail
    }

    /// Deletes `history.jsonl` if present.
    pub fn clear(&self) -> std::io::Result<()> {
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err),
        }
    }
}

enum HistoryCmd {
    Append(String),
    Get {
        limit: Option<usize>,
        reply: Sender<Vec<HistoryEntry>>,
    },
    Clear {
        reply: Sender<Result<(), String>>,
    },
}

/// Non-blocking history worker owning all file I/O on a dedicated `"wk-history"` thread.
pub struct HistoryWorker {
    tx: Option<Sender<HistoryCmd>>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

impl HistoryWorker {
    /// Spawns a `"wk-history"` worker rooted at `base_dir`.
    pub fn spawn(base_dir: PathBuf) -> Self {
        Self::spawn_with_on_change(base_dir, || {})
    }

    /// Spawns a `"wk-history"` worker rooted at `base_dir` that invokes `on_change` on updates.
    pub fn spawn_with_on_change<F>(base_dir: PathBuf, on_change: F) -> Self
    where
        F: Fn() + Send + 'static,
    {
        let (tx, rx) = unbounded::<HistoryCmd>();
        let store = HistoryStore::new(base_dir);
        let handle = thread::Builder::new()
            .name("wk-history".to_string())
            .spawn(move || {
                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        HistoryCmd::Append(text) => match store.add_entry(&text) {
                            Ok(true) => on_change(),
                            Ok(false) => {}
                            Err(err) => {
                                eprintln!("[whisperkey] failed to save history entry: {err}");
                            }
                        },
                        HistoryCmd::Get { limit, reply } => {
                            let entries = store.get_entries(limit);
                            let _ = reply.send(entries);
                        }
                        HistoryCmd::Clear { reply } => {
                            let res = store.clear().map_err(|err| {
                                let msg = format!("failed to clear history: {err}");
                                eprintln!("[whisperkey] {msg}");
                                msg
                            });
                            if res.is_ok() {
                                on_change();
                            }
                            let _ = reply.send(res);
                        }
                    }
                }
            })
            .expect("failed to spawn history worker thread");

        Self {
            tx: Some(tx),
            handle: Mutex::new(Some(handle)),
        }
    }

    /// Spawns a `"wk-history"` worker in the default user home directory.
    pub fn spawn_default_with_on_change<F>(on_change: F) -> Self
    where
        F: Fn() + Send + 'static,
    {
        Self::spawn_with_on_change(default_history_base_dir(), on_change)
    }

    /// Enqueues a completed utterance text for asynchronous persistence without blocking.
    pub fn enqueue_entry(&self, text: String) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(HistoryCmd::Append(text));
        }
    }

    /// Fetches the newest `limit` entries (default [`DEFAULT_LIMIT`]) from the worker thread.
    pub fn get_entries(&self, limit: Option<usize>) -> Vec<HistoryEntry> {
        let Some(tx) = &self.tx else {
            return Vec::new();
        };
        let (reply_tx, reply_rx) = bounded(1);
        if tx
            .send(HistoryCmd::Get {
                limit,
                reply: reply_tx,
            })
            .is_err()
        {
            return Vec::new();
        }
        reply_rx.recv().unwrap_or_default()
    }

    /// Clears the history file via the worker thread.
    pub fn clear(&self) -> Result<(), String> {
        let Some(tx) = &self.tx else {
            return Err("history worker is unavailable".to_string());
        };
        let (reply_tx, reply_rx) = bounded(1);
        tx.send(HistoryCmd::Clear { reply: reply_tx })
            .map_err(|_| "history worker channel closed".to_string())?;
        reply_rx
            .recv()
            .map_err(|_| "history worker failed to reply".to_string())?
    }
}

impl Drop for HistoryWorker {
    fn drop(&mut self) {
        drop(self.tx.take());
        if let Ok(mut guard) = self.handle.lock() {
            if let Some(handle) = guard.take() {
                let _ = handle.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{Duration, UNIX_EPOCH};

    use crossbeam_channel::unbounded;
    use tempfile::TempDir;

    use super::*;
    use crate::injection::{
        run_injection_loop_with_callbacks, Clipboard, Clock, InjectionError, PasteKeys,
        UtteranceGate,
    };
    use crate::state::TranscriptEvent;

    fn assert_valid_utc_iso8601(ts: &str) {
        assert!(
            ts.ends_with("+00:00"),
            "timestamp must have UTC +00:00 offset: {ts}"
        );
        let core = ts.strip_suffix("+00:00").unwrap();
        let (date_part, time_part) = core
            .split_once('T')
            .expect("timestamp must contain 'T' separator");
        let date_fields: Vec<&str> = date_part.split('-').collect();
        assert_eq!(date_fields.len(), 3, "invalid date part: {date_part}");
        let year: i32 = date_fields[0].parse().expect("year int");
        let month: u32 = date_fields[1].parse().expect("month int");
        let day: u32 = date_fields[2].parse().expect("day int");
        assert!((1970..=9999).contains(&year), "unexpected year: {year}");
        assert!((1..=12).contains(&month), "invalid month: {month}");
        assert!((1..=31).contains(&day), "invalid day: {day}");

        let (hms, micros_str) = time_part
            .split_once('.')
            .expect("timestamp must include microseconds");
        assert_eq!(micros_str.len(), 6, "expected 6 microsecond digits: {ts}");
        let _: u32 = micros_str.parse().expect("micros int");
        let hms_fields: Vec<&str> = hms.split(':').collect();
        assert_eq!(hms_fields.len(), 3, "invalid HMS part: {hms}");
        let hour: u32 = hms_fields[0].parse().expect("hour int");
        let minute: u32 = hms_fields[1].parse().expect("minute int");
        let second: u32 = hms_fields[2].parse().expect("second int");
        assert!(hour <= 23, "invalid hour: {hour}");
        assert!(minute <= 59, "invalid minute: {minute}");
        assert!(second <= 59, "invalid second: {second}");
    }

    #[test]
    fn format_utc_iso8601_matches_python_isoformat_for_known_instants() {
        assert_eq!(
            format_utc_iso8601(UNIX_EPOCH),
            "1970-01-01T00:00:00.000000+00:00"
        );
        // 2000-02-29T12:34:56.789012+00:00 (leap year divisible by 400)
        // Days from 1970-01-01 to 2000-02-29: 11016
        let secs_2000 = 11_016u64 * 86_400 + 12 * 3600 + 34 * 60 + 56;
        let t_2000 = UNIX_EPOCH + Duration::new(secs_2000, 789_012_000);
        assert_eq!(
            format_utc_iso8601(t_2000),
            "2000-02-29T12:34:56.789012+00:00"
        );
        // 2024-02-29T23:59:59.000001+00:00 -> days from 1970-01-01: 19782
        let secs_2024 = 19_782u64 * 86_400 + 23 * 3600 + 59 * 60 + 59;
        let t_2024 = UNIX_EPOCH + Duration::new(secs_2024, 1_000);
        assert_eq!(
            format_utc_iso8601(t_2024),
            "2024-02-29T23:59:59.000001+00:00"
        );
    }

    #[test]
    fn add_entry_strips_text_skips_empty_and_writes_valid_utc_timestamp() {
        let temp = TempDir::new().unwrap();
        let store = HistoryStore::new(temp.path());

        assert!(!store.add_entry("").unwrap());
        assert!(!store.add_entry("   \t\n  ").unwrap());
        assert!(!store.path().exists());

        assert!(store.add_entry("  hello world \n").unwrap());
        assert!(store.path().exists());

        let entries = store.get_entries(None);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].text, "hello world");
        assert_valid_utc_iso8601(&entries[0].timestamp);
    }

    #[test]
    fn get_entries_returns_newest_first_with_default_and_custom_limits() {
        let temp = TempDir::new().unwrap();
        let store = HistoryStore::new(temp.path());

        for i in 1..=120 {
            assert!(store.add_entry(&format!("entry {i}")).unwrap());
        }

        let default_entries = store.get_entries(None);
        assert_eq!(default_entries.len(), DEFAULT_LIMIT);
        assert_eq!(default_entries[0].text, "entry 120");
        assert_eq!(default_entries[99].text, "entry 21");

        let two = store.get_entries(Some(2));
        assert_eq!(two.len(), 2);
        assert_eq!(two[0].text, "entry 120");
        assert_eq!(two[1].text, "entry 119");

        assert!(store.get_entries(Some(0)).is_empty());
    }

    #[test]
    fn get_entries_skips_malformed_and_blank_lines() {
        let temp = TempDir::new().unwrap();
        let store = HistoryStore::new(temp.path());
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        fs::write(
            store.path(),
            concat!(
                "\n",
                "not json at all\n",
                "{\"timestamp\":\"2026-01-01T00:00:00+00:00\",\"text\":\"first valid\"}\n",
                "{\"wrong_field\":123}\n",
                "   \n",
                "{\"timestamp\":\"2026-01-01T00:01:00+00:00\",\"text\":\"café con leche\"}\n",
            ),
        )
        .unwrap();

        let entries = store.get_entries(None);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].text, "café con leche");
        assert_eq!(entries[1].text, "first valid");
    }

    #[test]
    fn add_entry_trims_file_to_500_newest_entries_atomically() {
        let temp = TempDir::new().unwrap();
        let store = HistoryStore::new(temp.path());

        for i in 1..=505 {
            assert!(store.add_entry(&format!("line {i}")).unwrap());
        }

        let raw = fs::read_to_string(store.path()).unwrap();
        let non_empty_lines: Vec<&str> = raw.lines().filter(|l| !l.trim().is_empty()).collect();
        assert_eq!(non_empty_lines.len(), MAX_ENTRIES);

        let all = store.get_entries(Some(600));
        assert_eq!(all.len(), MAX_ENTRIES);
        assert_eq!(all.first().unwrap().text, "line 505");
        assert_eq!(all.last().unwrap().text, "line 6");

        let dir_entries: Vec<_> = fs::read_dir(store.path().parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(dir_entries, vec!["history.jsonl".to_string()]);
    }

    #[test]
    fn clear_deletes_history_file_and_is_idempotent() {
        let temp = TempDir::new().unwrap();
        let store = HistoryStore::new(temp.path());

        store.clear().unwrap();
        assert!(store.add_entry("temporary note").unwrap());
        assert!(store.path().exists());

        store.clear().unwrap();
        assert!(!store.path().exists());
        assert!(store.get_entries(None).is_empty());

        store.clear().unwrap();
    }

    #[test]
    fn history_worker_persists_reads_and_clears_on_background_thread() {
        let temp = TempDir::new().unwrap();
        let worker = HistoryWorker::spawn(temp.path().to_path_buf());

        worker.enqueue_entry("one".to_string());
        worker.enqueue_entry("   ".to_string());
        worker.enqueue_entry("two".to_string());

        let entries = worker.get_entries(None);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].text, "two");
        assert_eq!(entries[1].text, "one");

        worker.clear().unwrap();
        assert!(worker.get_entries(None).is_empty());
    }

    #[test]
    fn injection_loop_records_one_entry_per_completed_utterance_and_skips_cancelled() {
        struct MemClipboard(Option<String>);
        impl Clipboard for MemClipboard {
            fn get_text(&mut self) -> Option<String> {
                self.0.clone()
            }
            fn set_text(&mut self, text: &str) -> Result<(), InjectionError> {
                self.0 = Some(text.to_string());
                Ok(())
            }
        }
        struct NoopPaste;
        impl PasteKeys for NoopPaste {
            fn send_paste(&mut self) -> Result<(), InjectionError> {
                Ok(())
            }
        }
        struct InstantClock(Duration);
        impl Clock for InstantClock {
            fn now_monotonic(&self) -> Duration {
                self.0
            }
            fn sleep(&mut self, d: Duration) {
                self.0 += d;
            }
        }

        let temp = TempDir::new().unwrap();
        let worker = std::sync::Arc::new(HistoryWorker::spawn(temp.path().to_path_buf()));
        let gate = UtteranceGate::new();

        // Utterance 1: multi-segment utterance joined as "Hello world"
        let e1 = gate.begin_utterance();
        // Utterance 2: cancelled after a non-final chunk; must write nothing to history
        let e2 = gate.begin_utterance();
        // Simulate cancelling utterance 2 before its chunks reach the loop
        let id_e2_a = UtteranceGate::encode_chunk_id(e2, 0);
        let id_e2_b = UtteranceGate::encode_chunk_id(e2, 1);
        gate.cancel_current();
        // Utterance 3: ends with an empty final chunk after a non-empty chunk
        let e3 = gate.begin_utterance();

        let (tx, rx) = unbounded();
        // e1 segments
        tx.send(TranscriptEvent {
            id: UtteranceGate::encode_chunk_id(e1, 0),
            text: "Hello".to_string(),
            inference_ms: 10,
            is_final: false,
        })
        .unwrap();
        tx.send(TranscriptEvent {
            id: UtteranceGate::encode_chunk_id(e1, 1),
            text: "   ".to_string(),
            inference_ms: 5,
            is_final: false,
        })
        .unwrap();
        tx.send(TranscriptEvent {
            id: UtteranceGate::encode_chunk_id(e1, 2),
            text: "world".to_string(),
            inference_ms: 12,
            is_final: true,
        })
        .unwrap();
        // e2 (cancelled) segments
        tx.send(TranscriptEvent {
            id: id_e2_a,
            text: "should not".to_string(),
            inference_ms: 8,
            is_final: false,
        })
        .unwrap();
        tx.send(TranscriptEvent {
            id: id_e2_b,
            text: "be saved".to_string(),
            inference_ms: 8,
            is_final: true,
        })
        .unwrap();
        // e3 segments with trailing empty final
        tx.send(TranscriptEvent {
            id: UtteranceGate::encode_chunk_id(e3, 0),
            text: "Trailing empty final".to_string(),
            inference_ms: 15,
            is_final: false,
        })
        .unwrap();
        tx.send(TranscriptEvent {
            id: UtteranceGate::encode_chunk_id(e3, 1),
            text: "".to_string(),
            inference_ms: 3,
            is_final: true,
        })
        .unwrap();
        drop(tx);

        let mut clipboard = MemClipboard(Some("keep".to_string()));
        let mut paste = NoopPaste;
        let mut clock = InstantClock(Duration::ZERO);
        let worker_cb = std::sync::Arc::clone(&worker);

        run_injection_loop_with_callbacks(
            rx,
            &mut clipboard,
            &mut paste,
            &mut clock,
            &gate,
            move |full_text| {
                worker_cb.enqueue_entry(full_text);
            },
        );

        let entries = worker.get_entries(None);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].text, "Trailing empty final");
        assert_eq!(entries[1].text, "Hello world");
    }
}
