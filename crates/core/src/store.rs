//! Things the user keeps: to-dos, own events, screen time. Plain JSON files, written atomically.
use crate::config::{PerformanceProfile, Theme};
use crate::date::Date;
use crate::layout::SnapPreset;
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

pub const WORKSPACE_PROFILES_FILE: &str = "workspace-profiles.json";

pub fn snap_preset_name(preset: SnapPreset) -> &'static str {
    match preset {
        SnapPreset::HalfLeft => "HalfLeft",
        SnapPreset::HalfRight => "HalfRight",
        SnapPreset::ThirdLeft => "ThirdLeft",
        SnapPreset::ThirdCenter => "ThirdCenter",
        SnapPreset::ThirdRight => "ThirdRight",
        SnapPreset::TwoThirdsLeft => "TwoThirdsLeft",
        SnapPreset::TwoThirdsRight => "TwoThirdsRight",
        SnapPreset::QuarterTopLeft => "QuarterTopLeft",
        SnapPreset::QuarterTopRight => "QuarterTopRight",
        SnapPreset::QuarterBottomLeft => "QuarterBottomLeft",
        SnapPreset::QuarterBottomRight => "QuarterBottomRight",
        SnapPreset::UltrawideLeft => "UltrawideLeft",
        SnapPreset::UltrawideCenter => "UltrawideCenter",
        SnapPreset::UltrawideRight => "UltrawideRight",
        SnapPreset::Center => "Center",
    }
}

pub fn parse_snap_preset(name: &str) -> Option<SnapPreset> {
    let trimmed = name.trim();
    SnapPreset::ALL.into_iter().find(|&p| snap_preset_name(p).eq_ignore_ascii_case(trimmed))
}

/// Validates an application identifier inside a Workspace Profile:
/// rejects empty strings, control characters, raw shell metacharacters (`| & ; > < \` $ \n \r`),
/// arbitrary script flags/URLs, and path traversal, while allowing AUMIDs or clean `.exe` paths.
pub fn valid_profile_app_id(app_id: &str) -> bool {
    if app_id.is_empty() || app_id.trim() != app_id || app_id.len() > 512 {
        return false;
    }
    if app_id.chars().any(char::is_control) {
        return false;
    }
    const FORBIDDEN_METACHARS: [char; 16] = ['|', '&', ';', '>', '<', '`', '$', '\n', '\r', '"', '\'', '(', ')', '{', '}', '*'];
    if app_id.chars().any(|c| FORBIDDEN_METACHARS.contains(&c)) || app_id.contains('?') {
        return false;
    }
    if app_id.contains("://") || app_id.starts_with("\\\\") || app_id.starts_with("//") {
        return false;
    }
    if app_id.split(['/', '\\']).any(|seg| seg == "..") || app_id.contains("..") {
        return false;
    }
    let lower = app_id.to_ascii_lowercase();
    if lower.ends_with(".exe") {
        // Must be a clean executable path/name without chained commands, embedded flags, or URLs.
        if lower.contains(".exe ")
            || lower.contains(".bat ")
            || lower.contains(".cmd ")
            || lower.contains(".ps1 ")
            || lower.contains(".vbs ")
            || lower.contains(".js ")
            || app_id.contains(" /")
            || app_id.contains(" -")
            || app_id.contains('!')
        {
            return false;
        }
        // Only a Windows drive-letter colon at index 1 (`C:\...`) is permitted.
        for (idx, ch) in app_id.char_indices() {
            if ch == ':' && !(idx == 1 && app_id.as_bytes().first().is_some_and(|b| b.is_ascii_alphabetic()) && matches!(app_id.as_bytes().get(2), Some(b'\\' | b'/'))) {
                return false;
            }
        }
        return !app_id.starts_with(['-', '/']);
    }

    // Otherwise treat as AUMID: single token, no whitespace, slashes, or colons, and not a script extension.
    if app_id.chars().any(|c| c.is_whitespace() || matches!(c, '\\' | '/' | ':')) {
        return false;
    }
    if !app_id.chars().next().is_some_and(|c| c.is_ascii_alphanumeric()) {
        return false;
    }
    if let Some((_, ext)) = lower.rsplit_once('.') {
        const SCRIPT_OR_UNSAFE_EXTS: &[&str] = &[
            "bat", "cmd", "ps1", "psm1", "psd1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "sh", "py", "rb", "pl", "lnk", "url", "scr", "com", "pif", "msi",
        ];
        if SCRIPT_OR_UNSAFE_EXTS.contains(&ext) {
            return false;
        }
    }
    app_id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '!'))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceSnapSlot {
    pub app_id: String,
    pub preset: String,
}

impl WorkspaceSnapSlot {
    pub fn validate(&self) -> Result<(), String> {
        if !valid_profile_app_id(&self.app_id) {
            return Err(format!("invalid snap slot app_id: {}", self.app_id));
        }
        if parse_snap_preset(&self.preset).is_none() {
            return Err(format!("invalid snap preset: {}", self.preset));
        }
        Ok(())
    }

    pub fn parsed_preset(&self) -> Option<SnapPreset> {
        parse_snap_preset(&self.preset)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub apps: Vec<String>,
    #[serde(default)]
    pub snap_slots: Vec<WorkspaceSnapSlot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<Theme>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub performance: Option<PerformanceProfile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus_minutes: Option<i64>,
}

impl WorkspaceProfile {
    pub fn validate(&self) -> Result<(), String> {
        if self.id.is_empty()
            || self.id.trim() != self.id
            || self.id.len() > 64
            || !self.id.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
            || !self.id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        {
            return Err(format!("invalid profile id: {}", self.id));
        }
        if self.name.trim().is_empty() || self.name.len() > 80 || self.name.chars().any(char::is_control) {
            return Err("invalid profile name".into());
        }
        for app in &self.apps {
            if !valid_profile_app_id(app) {
                return Err(format!("invalid app id: {app}"));
            }
        }
        for slot in &self.snap_slots {
            slot.validate()?;
        }
        if let Some(mins) = self.focus_minutes {
            if !(1..=240).contains(&mins) {
                return Err(format!("invalid focus_minutes: {mins}"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceRestorePlan {
    pub profile_id: String,
    pub apps_to_launch: Vec<String>,
    pub skipped_running: Vec<String>,
    pub snap_slots: Vec<WorkspaceSnapSlot>,
    pub theme: Option<Theme>,
    pub performance: Option<PerformanceProfile>,
    pub focus_minutes: Option<i64>,
}

fn app_id_matches(a: &str, b: &str) -> bool {
    if a.eq_ignore_ascii_case(b) {
        return true;
    }
    let a_low = a.to_ascii_lowercase();
    let b_low = b.to_ascii_lowercase();
    if a_low.ends_with(".exe") && b_low.ends_with(".exe") {
        let a_file = a_low.rsplit(['\\', '/']).next().unwrap_or(&a_low);
        let b_file = b_low.rsplit(['\\', '/']).next().unwrap_or(&b_low);
        let a_bare = !a_low.contains(['\\', '/']);
        let b_bare = !b_low.contains(['\\', '/']);
        if (a_bare || b_bare) && a_file == b_file {
            return true;
        }
    }
    false
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceProfileStore {
    pub profiles: Vec<WorkspaceProfile>,
    pub active: Option<String>,
}

impl Default for WorkspaceProfileStore {
    fn default() -> Self {
        Self::with_builtins()
    }
}

impl WorkspaceProfileStore {
    pub fn builtins() -> Vec<WorkspaceProfile> {
        vec![
            WorkspaceProfile {
                id: "coding".into(),
                name: "Coding".into(),
                apps: vec!["Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".into(), "Code.exe".into()],
                snap_slots: vec![
                    WorkspaceSnapSlot { app_id: "Code.exe".into(), preset: "TwoThirdsLeft".into() },
                    WorkspaceSnapSlot { app_id: "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".into(), preset: "ThirdRight".into() },
                ],
                theme: None,
                performance: Some(PerformanceProfile::Performance),
                focus_minutes: Some(45),
            },
            WorkspaceProfile {
                id: "office".into(),
                name: "Office".into(),
                apps: vec!["MSEdge".into(), "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App".into()],
                snap_slots: vec![
                    WorkspaceSnapSlot { app_id: "MSEdge".into(), preset: "HalfLeft".into() },
                    WorkspaceSnapSlot { app_id: "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App".into(), preset: "HalfRight".into() },
                ],
                theme: None,
                performance: Some(PerformanceProfile::Balanced),
                focus_minutes: None,
            },
            WorkspaceProfile {
                id: "study".into(),
                name: "Study".into(),
                apps: vec!["MSEdge".into(), "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App".into()],
                snap_slots: vec![
                    WorkspaceSnapSlot { app_id: "MSEdge".into(), preset: "TwoThirdsLeft".into() },
                    WorkspaceSnapSlot { app_id: "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App".into(), preset: "ThirdRight".into() },
                ],
                theme: None,
                performance: Some(PerformanceProfile::Balanced),
                focus_minutes: Some(50),
            },
            WorkspaceProfile {
                id: "meeting".into(),
                name: "Meeting".into(),
                apps: vec!["MSEdge".into(), "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App".into()],
                snap_slots: vec![WorkspaceSnapSlot { app_id: "MSEdge".into(), preset: "Center".into() }],
                theme: None,
                performance: Some(PerformanceProfile::Presentation),
                focus_minutes: Some(30),
            },
            WorkspaceProfile {
                id: "gaming".into(),
                name: "Gaming".into(),
                apps: vec!["Steam".into(), "Discord".into()],
                snap_slots: vec![],
                theme: Some(Theme::Dark),
                performance: Some(PerformanceProfile::Gaming),
                focus_minutes: None,
            },
        ]
    }

    pub fn with_builtins() -> Self {
        Self { profiles: Self::builtins(), active: None }
    }

    pub fn load_from(dir: &Path) -> Self {
        let path = dir.join(WORKSPACE_PROFILES_FILE);
        let Some(text) = read(&path) else {
            return Self::with_builtins();
        };
        let Ok(mut loaded) = serde_json::from_str::<Self>(&text) else {
            let _ = std::fs::rename(&path, path.with_extension("bad"));
            return Self::with_builtins();
        };
        loaded.profiles.retain(|p| p.validate().is_ok());
        if loaded.profiles.is_empty() {
            return Self::with_builtins();
        }
        if let Some(active) = &loaded.active {
            if !loaded.profiles.iter().any(|p| p.id == *active) {
                loaded.active = None;
            }
        }
        loaded
    }

    pub fn save_to(&self, dir: &Path) -> std::io::Result<()> {
        for p in &self.profiles {
            if let Err(e) = p.validate() {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, e));
            }
        }
        save(&dir.join(WORKSPACE_PROFILES_FILE), self)
    }

    pub fn get(&self, id: &str) -> Option<&WorkspaceProfile> {
        self.profiles.iter().find(|p| p.id.eq_ignore_ascii_case(id))
    }

    pub fn upsert(&mut self, mut profile: WorkspaceProfile) -> Result<(), String> {
        profile.validate()?;
        for slot in &mut profile.snap_slots {
            if let Some(p) = slot.parsed_preset() {
                slot.preset = snap_preset_name(p).to_string();
            }
        }
        if let Some(existing) = self.profiles.iter_mut().find(|p| p.id.eq_ignore_ascii_case(&profile.id)) {
            *existing = profile;
        } else {
            self.profiles.push(profile);
        }
        Ok(())
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.profiles.len();
        self.profiles.retain(|p| !p.id.eq_ignore_ascii_case(id));
        if self.active.as_ref().is_some_and(|a| a.eq_ignore_ascii_case(id)) {
            self.active = None;
        }
        self.profiles.len() < before
    }

    pub fn import_json(&mut self, text: &str) -> Result<usize, String> {
        #[derive(Deserialize)]
        struct JsonDoc {
            profiles: Vec<WorkspaceProfile>,
        }
        let incoming = if let Ok(doc) = serde_json::from_str::<JsonDoc>(text) {
            doc.profiles
        } else if let Ok(list) = serde_json::from_str::<Vec<WorkspaceProfile>>(text) {
            list
        } else if let Ok(single) = serde_json::from_str::<WorkspaceProfile>(text) {
            vec![single]
        } else {
            return Err("malformed workspace profile JSON".into());
        };
        if incoming.is_empty() {
            return Err("no workspace profiles in JSON".into());
        }
        for p in &incoming {
            p.validate()?;
        }
        let count = incoming.len();
        for p in incoming {
            self.upsert(p)?;
        }
        Ok(count)
    }

    pub fn import_toml(&mut self, text: &str) -> Result<usize, String> {
        #[derive(Deserialize)]
        struct TomlDoc {
            profiles: Vec<WorkspaceProfile>,
        }
        let incoming = if let Ok(doc) = toml::from_str::<TomlDoc>(text) {
            doc.profiles
        } else if let Ok(single) = toml::from_str::<WorkspaceProfile>(text) {
            vec![single]
        } else {
            return Err("malformed workspace profile TOML".into());
        };
        if incoming.is_empty() {
            return Err("no workspace profiles in TOML".into());
        }
        for p in &incoming {
            p.validate()?;
        }
        let count = incoming.len();
        for p in incoming {
            self.upsert(p)?;
        }
        Ok(count)
    }

    pub fn restore_plan(&self, id: &str, running_app_ids: &[String]) -> Option<WorkspaceRestorePlan> {
        let profile = self.get(id)?;
        let mut apps_to_launch = Vec::new();
        let mut skipped_running = Vec::new();
        for app in &profile.apps {
            if running_app_ids.iter().any(|r| app_id_matches(app, r)) {
                if !skipped_running.iter().any(|s: &String| app_id_matches(app, s)) {
                    skipped_running.push(app.clone());
                }
            } else if !apps_to_launch.iter().any(|l: &String| app_id_matches(app, l)) {
                apps_to_launch.push(app.clone());
            }
        }
        Some(WorkspaceRestorePlan {
            profile_id: profile.id.clone(),
            apps_to_launch,
            skipped_running,
            snap_slots: profile.snap_slots.clone(),
            theme: profile.theme,
            performance: profile.performance,
            focus_minutes: profile.focus_minutes,
        })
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

    #[test]
    fn workspace_profile_builtins_are_valid_and_complete() {
        let store = WorkspaceProfileStore::with_builtins();
        let names: Vec<_> = store.profiles.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Coding", "Office", "Study", "Meeting", "Gaming"]);
        for p in &store.profiles {
            assert!(p.validate().is_ok(), "built-in {} failed validation", p.id);
        }
    }

    #[test]
    fn workspace_profile_app_id_validation_blocks_injection_scripts_and_urls() {
        for good in [
            "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App",
            "Microsoft.Windows.Explorer",
            "MSEdge",
            "Code.exe",
            r"C:\Windows\System32\notepad.exe",
            r"C:\Program Files\Microsoft VS Code\Code.exe",
        ] {
            assert!(valid_profile_app_id(good), "expected valid: {good}");
        }

        for bad in [
            "",
            "   ",
            " notepad.exe",
            "notepad.exe ",
            "cmd.exe /c whoami",
            "cmd.exe /c calc.exe",
            "powershell.exe -NoProfile -Command calc",
            "powershell.exe -Enc AAA.exe",
            "notepad.exe & calc.exe",
            "notepad.exe | whoami",
            "notepad.exe;calc.exe",
            "notepad.exe > out.txt",
            "notepad.exe < in.txt",
            "`whoami`.exe",
            "$(whoami).exe",
            "notepad.exe\ncalc.exe",
            "notepad.exe\rcalc.exe",
            "https://example.com",
            "http://example.com/payload.exe",
            "ms-msdt:/id",
            r"\\server\share\tool.exe",
            r"..\..\evil.exe",
            "script.ps1",
            "run.bat",
            "drop.vbs",
            "evil.cmd",
            "--help",
        ] {
            assert!(!valid_profile_app_id(bad), "expected rejected: {bad:?}");
        }
    }

    #[test]
    fn workspace_profile_import_and_persistence_validate_and_reject_unsafe_entries() {
        let mut store = WorkspaceProfileStore::with_builtins();
        assert!(store.upsert(WorkspaceProfile {
            id: "research".into(),
            name: "Research".into(),
            apps: vec!["MSEdge".into(), r"C:\Tools\Reader.exe".into()],
            snap_slots: vec![WorkspaceSnapSlot { app_id: "MSEdge".into(), preset: "HalfLeft".into() }],
            theme: Some(Theme::Light),
            performance: Some(PerformanceProfile::Balanced),
            focus_minutes: Some(40),
        }).is_ok());
        assert!(store.get("research").is_some());

        // Reject bad preset or unsafe app in JSON/TOML atomically without mutating existing store.
        let before = store.clone();
        assert!(store.import_json(r#"{"id":"bad","name":"Bad","apps":["cmd.exe /c calc.exe"]}"#).is_err());
        assert!(store.import_json(r#"{"id":"bad2","name":"Bad2","apps":["MSEdge"],"snap_slots":[{"app_id":"MSEdge","preset":"NotAPreset"}]}"#).is_err());
        assert!(store.import_json("{not json").is_err());
        assert!(store.import_toml("id = \"bad\"\nname = \"Bad\"\napps = [\"https://evil.example\"]\n").is_err());
        assert!(store.import_toml("id = \"bad\"\nname = \"Bad\"\nfocus_minutes = 999\n").is_err());
        assert_eq!(store, before);

        // Valid JSON & TOML imports succeed.
        assert_eq!(
            store.import_json(r#"[{"id":"writing","name":"Writing","apps":["Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"],"snap_slots":[{"app_id":"Microsoft.WindowsNotepad_8wekyb3d8bbwe!App","preset":"Center"}]}]"#).unwrap(),
            1
        );
        assert_eq!(
            store.import_toml("[[profiles]]\nid = \"review\"\nname = \"Review\"\napps = [\"MSEdge\"]\nfocus_minutes = 25\n").unwrap(),
            1
        );
        assert!(store.get("writing").is_some());
        assert!(store.get("review").is_some());

        // Disk save & load round-trip.
        let dir = std::env::temp_dir().join(format!("goat-profiles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        store.active = Some("coding".into());
        store.save_to(&dir).unwrap();
        let loaded = WorkspaceProfileStore::load_from(&dir);
        assert_eq!(loaded, store);

        assert!(store.remove("coding"));
        assert_eq!(store.active, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn workspace_profile_restore_plan_avoids_duplicate_launches() {
        let mut store = WorkspaceProfileStore::with_builtins();
        store.upsert(WorkspaceProfile {
            id: "dev".into(),
            name: "Dev".into(),
            apps: vec![
                "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".into(),
                "Code.exe".into(),
                "code.exe".into(),
                "MSEdge".into(),
            ],
            snap_slots: vec![WorkspaceSnapSlot { app_id: "Code.exe".into(), preset: "TwoThirdsLeft".into() }],
            theme: Some(Theme::Dark),
            performance: Some(PerformanceProfile::Performance),
            focus_minutes: Some(45),
        }).unwrap();

        let running = vec![
            r"C:\Program Files\Microsoft VS Code\Code.exe".to_string(),
            "msedge".to_string(),
        ];
        let plan = store.restore_plan("dev", &running).expect("profile exists");
        assert_eq!(plan.apps_to_launch, vec!["Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"]);
        assert_eq!(plan.skipped_running, vec!["Code.exe", "MSEdge"]);
        assert_eq!(plan.snap_slots.len(), 1);
        assert_eq!(plan.focus_minutes, Some(45));
        assert!(store.restore_plan("missing", &running).is_none());
    }
}
