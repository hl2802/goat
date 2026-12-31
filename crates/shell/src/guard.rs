//! A second, tiny process that waits for the first one to end. However that happens, the
//! Windows taskbar comes back.
use goat_core::store::CrashTracker;
use goat_platform::{
    taskbar,
    util::{self, ProcessIdentity},
};
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::Duration;
use windows::core::{HSTRING, Owned};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;

/// What a program that has panicked ends with.
pub const PANIC: u32 = 101;

pub fn format_guard_target(id: ProcessIdentity) -> String {
    format!("{}:{}:{}", id.pid, id.create_time, id.session_id)
}

pub fn parse_guard_target(s: &str) -> Option<ProcessIdentity> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let parts: Vec<&str> = s.split(':').collect();
    match parts.as_slice() {
        [pid_s, ct_s, sid_s] => {
            let pid: u32 = pid_s.parse().ok()?;
            let create_time: u64 = ct_s.parse().ok()?;
            let session_id: u32 = sid_s.parse().ok()?;
            if pid == 0 || create_time == 0 {
                return None;
            }
            Some(ProcessIdentity { pid, create_time, session_id })
        }
        [pid_s] => {
            let pid: u32 = pid_s.parse().ok()?;
            if pid == 0 {
                return None;
            }
            Some(ProcessIdentity { pid, create_time: 0, session_id: 0 })
        }
        _ => None,
    }
}

fn spawn_arg(how: &str, target: &str) {
    if let Ok(exe) = std::env::current_exe() {
        // Its own process group, so closing a console does not take it along.
        let _ = Command::new(exe).args([how, target]).creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0).spawn();
    }
}
pub fn start() {
    let arg = util::process_identity(std::process::id()).map_or_else(|| std::process::id().to_string(), format_guard_target);
    spawn_arg("--guard", &arg);
}
/// The guard is started by a process that ends at once. That way it belongs to nobody, and
/// "End process tree" in Task Manager does not reach it.
pub fn detach_arg(arg: &str) {
    let Some(parsed) = parse_guard_target(arg) else { return };
    let target = if parsed.create_time == 0 {
        util::process_identity(parsed.pid).map_or_else(|| parsed.pid.to_string(), format_guard_target)
    } else {
        format_guard_target(parsed)
    };
    spawn_arg("--watch", &target);
}

fn restore_once_and_settle() {
    // The next copy may be there already. It looks after the taskbar itself.
    if !running() {
        taskbar::restore();
    }
    let second = Duration::from_secs(1);
    std::thread::sleep(second * 2);
    taskbar::settle();
}

fn finish_restore_loop() {
    let second = Duration::from_secs(1);
    // Explorer itself may be down, or just starting. Wait until there is a taskbar to give back,
    // unless another copy has taken over.
    for _ in 0..600 {
        if !taskbar::hidden() || running() {
            break;
        }
        std::thread::sleep(second);
        taskbar::restore();
        if !taskbar::hidden() {
            std::thread::sleep(second * 2);
            taskbar::settle();
        }
    }
}

/// The guard itself.
pub fn watch_arg(arg: &str) {
    let Some(parsed) = parse_guard_target(arg) else {
        taskbar::restore();
        return;
    };
    let target = if parsed.create_time == 0 {
        let Some(resolved) = util::process_identity(parsed.pid) else {
            restore_once_and_settle();
            finish_restore_loop();
            return;
        };
        resolved
    } else {
        parsed
    };
    watch_identity(target);
}

// The watcher keeps this manual-reset event alive through process teardown.
// Including the creation time prevents a reused PID from inheriting an old quit.
fn quit_event_name(target: ProcessIdentity) -> HSTRING {
    HSTRING::from(format!("Local\\GoatQuit-{}", format_guard_target(target)))
}

fn quit_event(target: ProcessIdentity) -> windows::core::Result<Owned<HANDLE>> {
    unsafe { Ok(Owned::new(CreateEventW(None, true, false, &quit_event_name(target))?)) }
}

pub fn notify_quit() {
    let Some(target) = util::process_identity(std::process::id()) else { return };
    unsafe {
        // Trial and safe-mode instances have no watcher.
        if let Ok(handle) = OpenEventW(EVENT_MODIFY_STATE, false, &quit_event_name(target)) {
            let event = Owned::new(handle);
            let _ = SetEvent(*event);
        }
    }
}

fn unexpected_exit(code: u32, event: Option<&Owned<HANDLE>>) -> bool {
    // If the watcher cannot verify intent, restore Explorer without relaunching.
    is_abnormal_exit(code) && event.is_some_and(|e| unsafe { WaitForSingleObject(**e, 0) == WAIT_TIMEOUT })
}

pub fn watch_identity(target: ProcessIdentity) {
    let quit = quit_event(target).ok();
    let Some(p) = util::open_verified(target, PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION) else {
        restore_once_and_settle();
        finish_restore_loop();
        return;
    };
    let code = unsafe {
        WaitForSingleObject(p, INFINITE);
        let mut code = 0;
        let _ = GetExitCodeProcess(p, &mut code);
        let _ = CloseHandle(p);
        code
    };
    let lived = util::process_lived_secs(target.create_time, util::now());
    restore_once_and_settle();

    let data_dir = util::data_dir();
    let mut tracker = CrashTracker::load_from(&data_dir);
    let allow_restart = if unexpected_exit(code, quit.as_ref()) {
        let tripped = tracker.record_crash(util::now());
        let _ = tracker.save_to(&data_dir);
        !tripped && should_restart(code, lived)
    } else {
        if code == 0 && !tracker.persistent_safe_mode && !tracker.recent_crashes.is_empty() {
            tracker.clear_streak();
            let _ = tracker.save_to(&data_dir);
        }
        false
    };
    if allow_restart && !running() {
        if let Ok(exe) = std::env::current_exe() {
            let _ = Command::new(exe).spawn();
        }
        return;
    }
    finish_restore_loop();
}

/// Each data folder has its own instance.
fn name() -> HSTRING {
    let id = util::data_dir().to_string_lossy().to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    HSTRING::from(format!("Local\\GoatShell-{id:016x}"))
}
fn running() -> bool {
    unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &name()).map(|m| CloseHandle(m)).is_ok() }
}
/// `true` when this is the only instance using this data folder.
pub fn alone() -> bool {
    unsafe {
        let Ok(m) = CreateMutexW(None, false, &name()) else { return false };
        // Kept open until the process ends, but not if it belongs to somebody else: it would outlive them.
        let ours = GetLastError() != ERROR_ALREADY_EXISTS;
        if !ours {
            let _ = CloseHandle(m);
        }
        ours
    }
}
/// Wait for a verified process instance to end, but not for longer than `time`.
pub fn ended(id: ProcessIdentity, time: Duration) -> bool {
    let Some(p) = util::open_verified(id, PROCESS_SYNCHRONIZE) else { return true };
    unsafe {
        let gone = WaitForSingleObject(p, time.as_millis() as u32) == WAIT_OBJECT_0;
        let _ = CloseHandle(p);
        gone
    }
}

fn is_abnormal_exit(code: u32) -> bool {
    code == PANIC || code >= 0xC000_0000
}

/// Only auto-restart on an unexpected crash after a stable run (prevents crash loops and
/// never restarts after an explicit user quit or normal exit).
fn should_restart(code: u32, lived_secs: i64) -> bool {
    is_abnormal_exit(code) && lived_secs > 60
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quit_survives_a_native_shutdown_fault_without_masking_another_instance() {
        let target = util::process_identity(std::process::id()).unwrap();
        let event = quit_event(target).unwrap();
        let other = quit_event(ProcessIdentity { create_time: target.create_time + 1, ..target }).unwrap();
        const INVALID_PARAMETER: u32 = 0xc000_000d;
        assert!(unexpected_exit(INVALID_PARAMETER, Some(&event)));
        assert!(should_restart(INVALID_PARAMETER, 61));
        notify_quit();
        assert!(!unexpected_exit(INVALID_PARAMETER, Some(&event)));
        assert!(!unexpected_exit(PANIC, Some(&event)));
        assert!(!unexpected_exit(INVALID_PARAMETER, None));
        assert!(unexpected_exit(INVALID_PARAMETER, Some(&other)));
    }

    #[test]
    fn guard_never_restarts_normal_exit_or_crash_loop() {
        assert!(!should_restart(0, 3600));
        assert!(!should_restart(1, 3600));
        assert!(!should_restart(PANIC, 10));
        assert!(!should_restart(0xC000_0005, 60));
        assert!(should_restart(PANIC, 61));
        assert!(should_restart(0xC000_0005, 120));
    }

    #[test]
    fn parse_guard_target_handles_full_identity_legacy_pid_and_rejects_malformed() {
        let id = ProcessIdentity { pid: 4321, create_time: 133_500_000_000_000_000, session_id: 2 };
        let encoded = format_guard_target(id);
        assert_eq!(encoded, "4321:133500000000000000:2");
        assert_eq!(parse_guard_target(&encoded), Some(id));

        // Legacy `<pid>` fallback.
        assert_eq!(parse_guard_target("4321"), Some(ProcessIdentity { pid: 4321, create_time: 0, session_id: 0 }));

        // Malformed or zero rejected.
        for bad in ["", "   ", "0", "0:100:1", "4321:0:1", "abc", "4321:100", "4321:100:1:2", "-5", "4321:abc:1"] {
            assert_eq!(parse_guard_target(bad), None, "{bad:?} should be rejected");
        }
    }

    #[test]
    fn ended_returns_true_immediately_on_identity_mismatch() {
        let mut id = util::process_identity(std::process::id()).unwrap();
        id.create_time ^= 1;
        assert!(ended(id, Duration::from_secs(5)));
    }
}
