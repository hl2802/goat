//! Hiding the Windows taskbar, and always being able to bring it back.
//!
//! Before anything is hidden the original state is written to an atomic versioned journal.
//! As long as that journal exists the taskbar is ours to restore: on exit, by the guard
//! process, or on the next start.
use crate::util::{current_session_id, data_dir, open_verified, process_identity, ProcessIdentity};
pub use goat_core::store::{JournalStatus, TaskbarJournal, TASKBAR_JOURNAL_SCHEMA};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::{GetCurrentProcessId, WaitForSingleObject, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const REHIDE_MAX_ATTEMPTS: usize = 5;
pub const REHIDE_WINDOW_MS: u64 = 10_000;

#[derive(Default, Debug)]
pub struct RehideLimiter {
    attempts: VecDeque<u64>,
}

impl RehideLimiter {
    pub fn allow_rehide(&mut self, now_ms: u64) -> bool {
        while self.attempts.front().is_some_and(|&t| t.saturating_add(REHIDE_WINDOW_MS) <= now_ms) {
            self.attempts.pop_front();
        }
        if self.attempts.len() >= REHIDE_MAX_ATTEMPTS {
            return false;
        }
        self.attempts.push_back(now_ms);
        true
    }

    pub fn reset(&mut self) {
        self.attempts.clear();
    }
}

static REHIDE_LIMITER: Mutex<RehideLimiter> = Mutex::new(RehideLimiter { attempts: VecDeque::new() });
static GENERATION: AtomicU64 = AtomicU64::new(1);

fn monotonic_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn journal_path_in(dir: &Path) -> PathBuf {
    dir.join("taskbar-journal.json")
}
fn legacy_note_in(dir: &Path) -> PathBuf {
    dir.join("taskbar.txt")
}

pub fn read_journal_in(dir: &Path) -> Option<TaskbarJournal> {
    let jp = journal_path_in(dir);
    if jp.exists() {
        if let Some(text) = goat_core::store::read(&jp) {
            if let Some(j) = TaskbarJournal::from_json(&text) {
                return Some(j);
            }
        }
    }
    let lp = legacy_note_in(dir);
    if lp.exists() {
        if let Some(text) = goat_core::store::read(&lp) {
            return Some(TaskbarJournal::from_legacy_text(&text, current_session_id().unwrap_or(0), ABS_ALWAYSONTOP));
        }
    }
    None
}

fn has_journal_in(dir: &Path) -> bool {
    journal_path_in(dir).exists() || legacy_note_in(dir).exists()
}

fn write_journal_in(dir: &Path, j: &TaskbarJournal) -> std::io::Result<()> {
    goat_core::store::save(&journal_path_in(dir), j)
}

fn remove_journal_in(dir: &Path) {
    let jp = journal_path_in(dir);
    let _ = std::fs::remove_file(&jp);
    let _ = std::fs::remove_file(jp.with_extension("tmp"));
    let _ = std::fs::remove_file(legacy_note_in(dir));
}

fn next_generation(prev: Option<&TaskbarJournal>) -> u64 {
    let floor = prev.map_or(0, |j| j.generation);
    let gen = GENERATION.fetch_add(1, SeqCst);
    if gen <= floor {
        let next = floor + 1;
        GENERATION.fetch_max(next + 1, SeqCst);
        next
    } else {
        gen
    }
}

/// Explorer's taskbars. The tray host of this app has the same class name and must not be touched.
pub fn explorer_bars() -> Vec<HWND> {
    let mut out = vec![];
    unsafe {
        for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
            let mut after = None;
            while let Ok(h) = FindWindowExW(None, after, class, None) {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid != GetCurrentProcessId() && crate::util::process_path(pid).is_some_and(|p| p.to_lowercase().ends_with("\\explorer.exe")) {
                    out.push(h);
                }
                after = Some(h);
            }
        }
    }
    out
}

// Commands of Explorer's taskbar. Microsoft does not document the numbers. The official ways look for the first taskbar and may find
// ours, or end in a message that no program can open this.
const RUN: usize = 401;
const SHOW_DESKTOP: usize = 407;

fn command(bar: HWND, id: usize) -> bool {
    unsafe { PostMessageW(Some(bar), WM_COMMAND, WPARAM(id), LPARAM(0)).is_ok() }
}
/// Hide all windows, or bring back those that were hidden. Explorer keeps track of them.
pub fn toggle_desktop() -> bool {
    explorer_bars().first().is_some_and(|b| command(*b, SHOW_DESKTOP))
}
/// Open the window that runs a command, and bring it to the front. Waits for it, so not for the interface.
pub fn run_dialog() -> bool {
    let Some(bar) = explorer_bars().first().copied() else { return false };
    let mut explorer = 0;
    unsafe { GetWindowThreadProcessId(bar, Some(&mut explorer)) };
    let dialogs = || {
        let (mut out, mut after) = (vec![], None);
        while let Ok(h) = unsafe { FindWindowExW(None, after, w!("#32770"), None) } {
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
            if pid == explorer && unsafe { IsWindowVisible(h) }.as_bool() {
                out.push(h);
            }
            after = Some(h);
        }
        out
    };
    let before = dialogs();
    if !command(bar, RUN) {
        return false;
    }
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(20));
        if let Some(h) = dialogs().into_iter().find(|h| !before.contains(h)) {
            crate::util::foreground(h);
            return true;
        }
    }
    false
}

fn data(h: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() }
}
fn set_state(state: u32) {
    if let Some(h) = explorer_bars().first() {
        let mut d = data(*h);
        d.lParam = LPARAM(state as isize);
        unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d) };
    }
}

/// Whoever asks Explorer for something waits for its answer, and on some computers that takes very long. So a thread
/// of its own does the asking, one thing after the other, and the interface never stands still for it.
fn ask(what: impl FnOnce() + Send + 'static) {
    type Job = Box<dyn FnOnce() + Send>;
    static ASKER: OnceLock<Sender<Job>> = OnceLock::new();
    let asker = ASKER.get_or_init(|| {
        let (tx, rx) = channel::<Job>();
        crate::util::thread("taskbar", move || rx.into_iter().for_each(|job| job()));
        tx
    });
    let _ = asker.send(Box::new(what));
}
/// Wait until all that was asked so far is done, but not for longer than that.
pub fn finish(time: Duration) -> bool {
    let (tx, rx) = channel();
    ask(move || {
        let _ = tx.send(());
    });
    let since = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(5)) {
            Ok(()) => return true,
            Err(RecvTimeoutError::Timeout) if since.elapsed() < time => unsafe {
                // Explorer may be waiting for one of our windows itself. This lets them answer, and nothing else.
                let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
            },
            Err(_) => return false,
        }
    }
}

/// It is being given back, so nobody may hide it again.
static RETURNED: AtomicBool = AtomicBool::new(false);

pub fn hidden() -> bool {
    has_journal_in(&data_dir())
}

fn current_owner_identity() -> ProcessIdentity {
    let pid = unsafe { GetCurrentProcessId() };
    process_identity(pid).unwrap_or(ProcessIdentity { pid, create_time: 0, session_id: current_session_id().unwrap_or(0) })
}

pub fn stage_takeover_in(dir: &Path, owner: ProcessIdentity, snapshot_state: u32) -> std::io::Result<TaskbarJournal> {
    let existing = read_journal_in(dir);
    let original_appbar_state = existing.as_ref().map_or(snapshot_state, |j| j.original_appbar_state);
    let generation = next_generation(existing.as_ref());
    let staged = TaskbarJournal {
        schema_version: TASKBAR_JOURNAL_SCHEMA,
        generation,
        session_id: owner.session_id,
        owner_pid: owner.pid,
        owner_create_time: owner.create_time,
        original_appbar_state,
        status: JournalStatus::Staged,
    };
    write_journal_in(dir, &staged)?;
    let active = TaskbarJournal { status: JournalStatus::Active, ..staged };
    if let Err(e) = write_journal_in(dir, &active) {
        if existing.is_none() {
            let _ = std::fs::remove_file(journal_path_in(dir));
        }
        return Err(e);
    }
    let _ = std::fs::remove_file(legacy_note_in(dir));
    Ok(active)
}

fn should_restore_journal(j: &TaskbarJournal, cur_session: Option<u32>, owner_alive: bool) -> bool {
    if j.generation == 0 {
        return true;
    }
    match cur_session {
        Some(s) if s != j.session_id => !owner_alive,
        _ => true,
    }
}

fn is_journal_owner_alive(j: &TaskbarJournal) -> bool {
    if j.owner_pid == 0 || j.owner_create_time == 0 {
        return false;
    }
    let id = ProcessIdentity { pid: j.owner_pid, create_time: j.owner_create_time, session_id: j.session_id };
    let Some(h) = open_verified(id, PROCESS_SYNCHRONIZE) else {
        return false;
    };
    let alive = unsafe { WaitForSingleObject(h, 0) } == WAIT_TIMEOUT;
    unsafe {
        let _ = CloseHandle(h);
    }
    alive
}

pub fn restore_with<F>(dir: &Path, cur_session: Option<u32>, is_owner_alive: impl FnOnce(&TaskbarJournal) -> bool, apply: F) -> bool
where
    F: FnOnce(u32) -> bool,
{
    let Some(mut journal) = read_journal_in(dir) else { return false };
    if !should_restore_journal(&journal, cur_session, is_owner_alive(&journal)) {
        return false;
    }
    journal.status = JournalStatus::Restoring;
    let _ = write_journal_in(dir, &journal);
    let verified = apply(journal.original_appbar_state);
    if verified {
        remove_journal_in(dir);
    }
    verified
}

pub fn hide() {
    ask(|| {
        let dir = data_dir();
        let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data(HWND::default())) } as u32;
        if stage_takeover_in(&dir, current_owner_identity(), state).is_err() {
            // Abort takeover and remain in coexist mode if snapshot/atomic write fails.
            return;
        }
        if let Ok(mut lim) = REHIDE_LIMITER.lock() {
            lim.reset();
        }
        RETURNED.store(false, SeqCst);
        // Out of sight first: that needs no answer.
        cover();
        set_state(ABS_AUTOHIDE);
        cover();
    });
}
/// Hide what Explorer has shown again.
pub fn cover() {
    if RETURNED.load(SeqCst) || !hidden() {
        return;
    }
    for h in explorer_bars() {
        unsafe {
            if IsWindowVisible(h).as_bool() {
                // Not waiting: if Explorer hangs, the bar must not hang with it.
                let _ = ShowWindowAsync(h, SW_HIDE);
            }
        }
    }
}
/// After Explorer restarted: its new taskbar knows nothing of the old one.
pub fn cover_again() {
    if RETURNED.load(SeqCst) || !hidden() {
        return;
    }
    let allowed = REHIDE_LIMITER.lock().map(|mut l| l.allow_rehide(monotonic_ms())).unwrap_or(true);
    if !allowed {
        RETURNED.store(true, SeqCst);
        ask(restore);
        return;
    }
    cover();
    ask(|| {
        if !RETURNED.load(SeqCst) && hidden() {
            set_state(ABS_AUTOHIDE);
            cover();
        }
    });
}
/// Put everything back, without waiting for Explorer longer than that. The guard does what is not done by then.
pub fn give_back(time: Duration) {
    ask(restore);
    if !time.is_zero() {
        finish(time);
    }
}
/// Put everything back. Safe to call at any time, from any process, but it waits for Explorer.
pub fn restore() {
    let dir = data_dir();
    let Some(mut journal) = read_journal_in(&dir) else { return };
    if !should_restore_journal(&journal, current_session_id(), is_journal_owner_alive(&journal)) {
        return;
    }
    let bars = explorer_bars();
    if bars.is_empty() {
        // Explorer is not running; it will start with a visible taskbar and the journal stays for later.
        return;
    }
    RETURNED.store(true, SeqCst);
    if let Ok(mut lim) = REHIDE_LIMITER.lock() {
        lim.reset();
    }
    journal.status = JournalStatus::Restoring;
    let _ = write_journal_in(&dir, &journal);
    let show = |target_bars: &[HWND]| {
        for h in target_bars {
            unsafe {
                let _ = ShowWindowAsync(*h, SW_SHOWNA);
            }
        }
    };
    show(&bars);
    set_state(journal.original_appbar_state);
    let all_visible = || {
        let current = explorer_bars();
        !current.is_empty() && current.iter().all(|h| unsafe { IsWindowVisible(*h).as_bool() })
    };
    let mut visible = all_visible();
    for _ in 0..3 {
        if visible {
            break;
        }
        show(&bars);
        std::thread::sleep(Duration::from_millis(30));
        visible = all_visible();
    }
    if visible {
        // Not before Explorer bars are verified visible. Otherwise keep journal for `--restore` / guard retry.
        remove_journal_in(&dir);
    }
    // Another copy that is still running may have hidden it in the meantime.
    show(&bars);
}

/// A taskbar that hides itself can come back stuck in view, until the pointer passes over it.
/// Called once things have calmed down after `restore`.
pub fn settle() {
    let stuck = || unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        explorer_bars().into_iter().any(|h| {
            let mut r = RECT::default();
            let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let ok = IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool();
            let s = m.rcMonitor;
            let inside = (r.right.min(s.right) - r.left.max(s.left)).max(0) * (r.bottom.min(s.bottom) - r.top.max(s.top)).max(0);
            // In use, or meant to be there: not stuck.
            ok && inside * 2 > (r.right - r.left) * (r.bottom - r.top) && !PtInRect(&r, p).as_bool()
        })
    };
    let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data(HWND::default())) } as u32;
    if state & ABS_AUTOHIDE != 0 && !hidden() && stuck() {
        set_state(ABS_ALWAYSONTOP);
        set_state(state);
    }
}

/// The screen-edge rectangle a strip reserves on `m`.
pub fn strip_rect(m: &crate::util::Monitor, top: bool, height: i32) -> RECT {
    let h = height.max(0);
    let (from, to) = if top { (m.y, m.y + h) } else { (m.y + m.h - h, m.y + m.h) };
    RECT { left: m.x, top: from, right: m.x + m.w, bottom: to }
}

/// Whether `work` (`left, top, right, bottom`) still overlaps the reserved edge strip.
pub fn strip_uncovered(work: (i32, i32, i32, i32), m: &crate::util::Monitor, top: bool, height: i32) -> bool {
    if height <= 0 {
        return false;
    }
    if top {
        work.1 < m.y + height
    } else {
        work.3 > m.y + m.h - height
    }
}

/// Current work area of `monitor` as `(left, top, right, bottom)`.
pub fn work_area(monitor: isize) -> Option<(i32, i32, i32, i32)> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(HMONITOR(monitor as _), &mut info).as_bool() }.then(|| {
        let r = info.rcWork;
        (r.left, r.top, r.right, r.bottom)
    })
}

/// Reserves a strip along the screen edge, so maximised windows do not go under the bar.
pub struct Strip {
    hwnd: isize,
}
impl Strip {
    pub fn new(hwnd: isize, message: u32) -> Strip {
        ask(move || {
            let mut d = data(crate::util::hwnd(hwnd));
            d.uCallbackMessage = message;
            unsafe { SHAppBarMessage(ABM_NEW, &mut d) };
        });
        Strip { hwnd }
    }
    pub fn set(&self, m: &crate::util::Monitor, top: bool, height: i32) {
        let rc = strip_rect(m, top, height);
        let edge = if top { ABE_TOP } else { ABE_BOTTOM };
        let hwnd = self.hwnd;
        ask(move || {
            let mut d = data(crate::util::hwnd(hwnd));
            d.uEdge = edge;
            d.rc = rc;
            // No ABM_QUERYPOS: the bar's place is fixed, only the reservation matters.
            unsafe { SHAppBarMessage(ABM_SETPOS, &mut d) };
        });
    }
}
impl Drop for Strip {
    fn drop(&mut self) {
        let h = self.hwnd;
        ask(move || {
            unsafe { SHAppBarMessage(ABM_REMOVE, &mut data(crate::util::hwnd(h))) };
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "shows the real desktop twice, run with goat replacing the taskbar"]
    fn show_desktop_minimizes_and_restores_a_window() {
        unsafe {
            let h = CreateWindowExW(WS_EX_APPWINDOW, w!("STATIC"), w!("goat test"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 80, 80, 240, 100, None, None, None, None).unwrap();
            let settle = || {
                let until = Instant::now() + Duration::from_millis(800);
                while Instant::now() < until {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&msg);
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            };
            settle();
            for minimized in [true, false] {
                assert!(toggle_desktop());
                settle();
                assert_eq!(IsIconic(h).as_bool(), minimized);
            }
            DestroyWindow(h).unwrap();
        }
    }

    #[test]
    fn strip_rect_and_work_area_check_top_and_bottom() {
        let m = crate::util::Monitor { id: 1, name: String::new(), x: -1920, y: 120, w: 1920, h: 1200, scale: 1.0, primary: false };
        let bottom = strip_rect(&m, false, 60);
        assert_eq!((bottom.left, bottom.top, bottom.right, bottom.bottom), (-1920, 1260, 0, 1320));
        let top = strip_rect(&m, true, 60);
        assert_eq!((top.left, top.top, top.right, top.bottom), (-1920, 120, 0, 180));

        // Full monitor work area leaves the strip uncovered.
        assert!(strip_uncovered((-1920, 120, 0, 1320), &m, false, 60));
        assert!(strip_uncovered((-1920, 120, 0, 1320), &m, true, 60));
        // Exact reservation or extra space reserved by another bar is covered.
        assert!(!strip_uncovered((-1920, 120, 0, 1260), &m, false, 60));
        assert!(!strip_uncovered((-1920, 120, 0, 1200), &m, false, 60));
        assert!(!strip_uncovered((-1920, 180, 0, 1320), &m, true, 60));
        assert!(!strip_uncovered((-1920, 220, 0, 1320), &m, true, 60));
        assert!(!strip_uncovered((-1920, 120, 0, 1320), &m, false, 0));
    }
    #[test]
    #[ignore = "opens a window of Windows for a moment"]
    fn the_run_window_comes_to_the_front() {
        assert!(run_dialog());
        std::thread::sleep(Duration::from_millis(200));
        unsafe {
            let h = GetForegroundWindow();
            let mut name = [0; 20];
            let n = GetClassNameW(h, &mut name) as usize;
            assert_eq!(String::from_utf16_lossy(&name[..n]), "#32770");
            PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
        }
    }
    #[test]
    fn nobody_waits_for_an_explorer_that_does_not_answer() {
        let (tx, rx) = channel::<()>();
        let (done, order) = channel();
        let first = done.clone();
        ask(move || {
            let _ = rx.recv();
            let _ = first.send(1);
        });
        ask(move || {
            let _ = done.send(2);
        });
        assert!(!finish(Duration::from_millis(30)), "it is still busy, and we go on");
        drop(tx);
        assert!(finish(Duration::from_secs(5)));
        assert_eq!(order.iter().collect::<Vec<_>>(), [1, 2]);
    }
    #[test]
    fn rehide_limiter_caps_at_five_per_ten_seconds() {
        let mut lim = RehideLimiter::default();
        for t in [0, 500, 1000, 2000, 9999] {
            assert!(lim.allow_rehide(t), "attempt at {t} should be allowed");
        }
        // 6th attempt within 10s is rejected.
        assert!(!lim.allow_rehide(9999));
        // Once t=0 ages out (>= 10_000 ms), another rehide is allowed.
        assert!(lim.allow_rehide(10_000));
        assert!(!lim.allow_rehide(10_200));
        lim.reset();
        assert!(lim.allow_rehide(10_200));
    }
    #[test]
    fn journal_takeover_legacy_migration_and_idempotent_restore() {
        let dir = std::env::temp_dir().join(format!("goat-taskbar-journal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Idempotent restore when no journal exists: never calls apply.
        let mut called = false;
        assert!(!restore_with(&dir, Some(1), |_| false, |_| {
            called = true;
            true
        }));
        assert!(!called);

        // Legacy taskbar.txt read-fallback and migration preserves original_appbar_state.
        std::fs::write(legacy_note_in(&dir), "2").unwrap();
        let legacy = read_journal_in(&dir).expect("legacy journal");
        assert_eq!(legacy.original_appbar_state, 2);
        assert_eq!(legacy.generation, 0);

        let owner = ProcessIdentity { pid: 1234, create_time: 999_000, session_id: 3 };
        let active = stage_takeover_in(&dir, owner, 99).unwrap();
        assert_eq!(active.status, JournalStatus::Active);
        assert_eq!(active.original_appbar_state, 2);
        assert!(!legacy_note_in(&dir).exists(), "legacy note migrated");
        assert_eq!(read_journal_in(&dir).unwrap(), active);

        // Cross-session restore blocked while owner is alive.
        assert!(!restore_with(&dir, Some(99), |_| true, |_| true));
        assert!(has_journal_in(&dir));

        // If Explorer bars fail visibility verification, journal is kept.
        assert!(!restore_with(&dir, Some(3), |_| true, |_| false));
        assert!(has_journal_in(&dir));

        // Verified restore restores original state and removes journal.
        let mut restored_state = None;
        assert!(restore_with(&dir, Some(3), |_| true, |s| {
            restored_state = Some(s);
            true
        }));
        assert_eq!(restored_state, Some(2));
        assert!(!has_journal_in(&dir));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
