//! Things the user keeps: to-dos, own events, screen time. Plain JSON files, written atomically.
use crate::date::Date;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

/// The text of a file, or `None` if there is no such file. What the program cannot read it would
/// replace with the next save, so a file that is busy is tried again, and one that is not proper
/// text is copied to `.bad` first.
pub fn read(path: &Path) -> Option<String> {
    for wait in [0, 50, 150, 400, 900] {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        match std::fs::read(path) {
            Ok(b) => {
                if let Some(b) = b.strip_prefix(&[0xff, 0xfe]) {
                    // What Notepad calls Unicode.
                    return Some(String::from_utf16_lossy(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()));
                }
                let b = b.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&b);
                if std::str::from_utf8(b).is_err() {
                    let _ = std::fs::copy(path, path.with_extension("bad"));
                }
                return Some(String::from_utf8_lossy(b).into_owned());
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(_) => {}
        }
    }
    let _ = std::fs::rename(path, path.with_extension("bad"));
    None
}

/// Reads a file, or gives the default. A file that makes no sense is kept as `.bad`.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Some(text) = read(path) else { return T::default() };
    serde_json::from_str(&text).unwrap_or_else(|_| {
        let _ = std::fs::rename(path, path.with_extension("bad"));
        T::default()
    })
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    write_atomic(path, serde_json::to_string_pretty(value)?.as_bytes())
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    // Or a power cut could leave the new name with nothing behind it.
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

/// A timer that outlives a restart of the program.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeptTimer {
    pub total: i64,
    /// Milliseconds that were left when it was written down.
    pub left: i64,
    /// That moment, in seconds since 1970.
    pub at: i64,
    pub paused: bool,
    pub focus: bool,
}
impl KeptTimer {
    /// Milliseconds left now, if it still runs.
    pub fn now(&self, utc: i64) -> Option<i64> {
        let gone = if self.paused { 0 } else { (utc - self.at).max(0) * 1000 };
        Some(self.left - gone).filter(|l| self.total > 0 && *l > 0)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Todo {
    pub text: String,
    pub done: bool,
    pub day: Date,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnEvent {
    pub title: String,
    pub start: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ScreenTime {
    /// Day → app → seconds.
    pub days: BTreeMap<String, BTreeMap<String, i64>>,
}

impl ScreenTime {
    pub fn add(&mut self, day: Date, app: &str, secs: i64) {
        *self.days.entry(day.key()).or_default().entry(app.to_string()).or_default() += secs;
        let oldest = day.add(-60).key();
        self.days.retain(|k, _| *k >= oldest);
    }
    pub fn total(&self, day: Date) -> i64 {
        self.days.get(&day.key()).map_or(0, |d| d.values().sum())
    }
    pub fn top(&self, day: Date, n: usize) -> Vec<(String, i64)> {
        let mut v: Vec<_> = self.days.get(&day.key()).into_iter().flatten().map(|(a, s)| (a.clone(), *s)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v.truncate(n);
        v
    }
}

/// goat is removed and the settings stay: what nobody would miss goes, copies of what is elsewhere and notes of the program to itself.
pub fn forget(dir: &Path) {
    for f in ["claude.json", "crash.txt", "crash-state.json", "taskbar-journal.json", "update.json", "timer.json"] {
        let _ = std::fs::remove_file(dir.join(f));
    }
    let _ = std::fs::remove_dir_all(dir.join("calendars"));
    // Only goes if nothing is left in it.
    let _ = std::fs::remove_dir(dir);
}

pub const TASKBAR_JOURNAL_SCHEMA: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum JournalStatus {
    Staged,
    Active,
    Restoring,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskbarJournal {
    pub schema_version: u32,
    pub generation: u64,
    pub session_id: u32,
    pub owner_pid: u32,
    pub owner_create_time: u64,
    pub original_appbar_state: u32,
    pub status: JournalStatus,
}

impl TaskbarJournal {
    pub fn from_json(text: &str) -> Option<Self> {
        let j: Self = serde_json::from_str(text).ok()?;
        (j.schema_version == TASKBAR_JOURNAL_SCHEMA).then_some(j)
    }

    pub fn from_legacy_text(text: &str, session_id: u32, default_appbar_state: u32) -> Self {
        let original_appbar_state = text.trim().parse::<u32>().unwrap_or(default_appbar_state);
        Self {
            schema_version: TASKBAR_JOURNAL_SCHEMA,
            generation: 0,
            session_id,
            owner_pid: 0,
            owner_create_time: 0,
            original_appbar_state,
            status: JournalStatus::Active,
        }
    }
}

pub const CRASH_WINDOW_SECS: i64 = 120;
pub const CRASH_LIMIT: usize = 3;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CrashTracker {
    pub recent_crashes: Vec<i64>,
    pub persistent_safe_mode: bool,
}

impl CrashTracker {
    pub fn record_crash(&mut self, now_unix: i64) -> bool {
        self.recent_crashes.retain(|&ts| ts <= now_unix && now_unix - ts <= CRASH_WINDOW_SECS);
        self.recent_crashes.push(now_unix);
        if self.recent_crashes.len() >= CRASH_LIMIT {
            self.persistent_safe_mode = true;
        }
        self.persistent_safe_mode
    }

    pub fn clear_safe_mode(&mut self) {
        self.persistent_safe_mode = false;
        self.recent_crashes.clear();
    }

    pub fn clear_streak(&mut self) {
        self.recent_crashes.clear();
    }

    pub fn load_from(dir: &Path) -> Self {
        load(&dir.join("crash-state.json"))
    }

    pub fn save_to(&self, dir: &Path) -> std::io::Result<()> {
        save(&dir.join("crash-state.json"), self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_timer_goes_on() {
        let t = KeptTimer { total: 600, left: 90_000, at: 1000, paused: false, focus: true };
        assert_eq!((t.now(1002), t.now(990), t.now(1090)), (Some(88_000), Some(90_000), None));
        assert_eq!(KeptTimer { paused: true, ..t }.now(5000), Some(90_000));
        assert_eq!(KeptTimer::default().now(0), None);
    }
    #[test]
    fn forgets_only_what_is_not_the_users() {
        let dir = std::env::temp_dir().join(format!("goat-forget-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("calendars")).unwrap();
        for f in ["claude.json", "crash.txt", "update.json", "calendars/a.ics", "config.toml", "todos.json"] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        forget(&dir);
        let mut left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["config.toml", "todos.json"]);
        left.iter().for_each(|f| std::fs::remove_file(dir.join(f)).unwrap());
        forget(&dir);
        assert!(!dir.exists(), "an empty folder is of no use to anyone");
    }
    #[test]
    fn broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("goat-test-{}.json", std::process::id()));
        std::fs::write(&p, "{oops").unwrap();
        let v: Vec<Todo> = load(&p);
        assert!(v.is_empty() && p.with_extension("bad").exists());
        save(&p, &vec![Todo { text: "x".into(), done: true, day: Date::new(2026, 1, 2) }]).unwrap();
        assert_eq!(load::<Vec<Todo>>(&p).len(), 1);
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(p.with_extension("bad"));
    }
    #[test]
    fn reads_what_editors_write() {
        let p = std::env::temp_dir().join(format!("goat-read-{}.txt", std::process::id()));
        let bad = p.with_extension("bad");
        assert_eq!(read(&p), None);
        for (bytes, text, kept) in [(&b"\xef\xbb\xbf\xc5\xbb"[..], "Ż", false), (b"\xff\xfe\x7b\x01a\0", "Ża", false), (b"a = \xaf", "a = \u{fffd}", true)] {
            std::fs::write(&p, bytes).unwrap();
            assert_eq!((read(&p).as_deref(), bad.exists()), (Some(text), kept));
        }
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(&bad);
    }
    #[test]
    fn screen_time() {
        let mut s = ScreenTime::default();
        let d = Date::new(2026, 12, 24);
        s.add(d.add(-100), "Old", 5);
        s.add(d, "Edge", 60);
        s.add(d, "Notepad", 90);
        s.add(d, "Edge", 60);
        assert_eq!((s.total(d), s.top(d, 1)), (210, vec![("Edge".into(), 120)]));
        assert_eq!(s.days.len(), 1);
    }
    #[test]
    fn taskbar_journal_roundtrip_and_legacy() {
        let dir = std::env::temp_dir().join(format!("goat-journal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("taskbar-journal.json");
        let j = TaskbarJournal {
            schema_version: TASKBAR_JOURNAL_SCHEMA,
            generation: 2,
            session_id: 1,
            owner_pid: 4242,
            owner_create_time: 133_000_000_000_000_000,
            original_appbar_state: 1,
            status: JournalStatus::Staged,
        };
        save(&path, &j).unwrap();
        let loaded: TaskbarJournal = serde_json::from_str(&read(&path).unwrap()).unwrap();
        assert_eq!(loaded, j);

        let legacy = TaskbarJournal::from_legacy_text("3\n", 7, 1);
        assert_eq!(legacy.schema_version, 1);
        assert_eq!(legacy.generation, 0);
        assert_eq!(legacy.session_id, 7);
        assert_eq!(legacy.original_appbar_state, 3);
        assert_eq!(legacy.status, JournalStatus::Active);

        let legacy_bad = TaskbarJournal::from_legacy_text("oops", 7, 1);
        assert_eq!(legacy_bad.original_appbar_state, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn crash_tracker_trips_and_clears_safe_mode() {
        let mut t = CrashTracker::default();
        assert!(!t.record_crash(1000));
        assert!(!t.record_crash(1060));
        assert!(!t.persistent_safe_mode);
        // 3rd crash within 120s trips persistent safe mode.
        assert!(t.record_crash(1119));
        assert!(t.persistent_safe_mode);

        // Clearing safe mode resets BOTH persistent_safe_mode and recent_crashes.
        t.clear_safe_mode();
        assert!(!t.persistent_safe_mode);
        assert!(t.recent_crashes.is_empty());

        // Immediate single crash right after clearing does not re-trip.
        assert!(!t.record_crash(1125));

        // Spaced crashes outside 120s window prune older entries and never trip.
        let mut spaced = CrashTracker::default();
        assert!(!spaced.record_crash(1000));
        assert!(!spaced.record_crash(1100));
        assert!(!spaced.record_crash(1200)); // 1000 is pruned (>120s)
        assert!(!spaced.persistent_safe_mode);
        assert_eq!(spaced.recent_crashes, vec![1100, 1200]);

        // Clean exit clears streak.
        spaced.clear_streak();
        assert!(spaced.recent_crashes.is_empty());
        assert!(!spaced.persistent_safe_mode);

        // Disk persistence round-trip.
        let dir = std::env::temp_dir().join(format!("goat-crash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut disk = CrashTracker::default();
        disk.record_crash(10);
        disk.record_crash(20);
        disk.record_crash(30);
        disk.save_to(&dir).unwrap();
        let reloaded = CrashTracker::load_from(&dir);
        assert!(reloaded.persistent_safe_mode);
        assert_eq!(reloaded.recent_crashes, vec![10, 20, 30]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
