//! Ending an app: the confirm → polite close → force flow (pure), and the
//! Win32 calls that carry it out.

use std::collections::HashMap;

use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HWND, LPARAM, WAIT_TIMEOUT, WPARAM};
use windows::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation, TokenSessionId,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, OpenProcessToken, PROCESS_ACCESS_RIGHTS,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetShellWindow, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, SC_CLOSE,
    SW_SHOWNORMAL, WM_CLOSE, WM_SYSCOMMAND,
};
use windows::core::{BOOL, PWSTR, w};

use super::calc::{ProcId, is_protected};

/// How long a polite close may take before Force end is offered.
pub const FORCE_AFTER_MS: u64 = 3000;

#[derive(Clone, Debug, PartialEq)]
pub enum EndState {
    Idle,
    Confirm { key: String },
    Closing { key: String, since_ms: u64 },
    OfferForce { key: String },
    Done,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EndEvent {
    Request(String),
    Confirm,
    Force,
    Cancel,
    Tick,
    AllExited,
}

pub fn end_step(s: &EndState, ev: EndEvent, now_ms: u64) -> EndState {
    use EndState::*;
    match (s, ev) {
        (_, EndEvent::Cancel) => Idle,
        (_, EndEvent::Request(key)) => Confirm { key },
        (Confirm { key }, EndEvent::Confirm) => Closing { key: key.clone(), since_ms: now_ms },
        (Closing { key, since_ms }, EndEvent::Tick) if now_ms.saturating_sub(*since_ms) >= FORCE_AFTER_MS => {
            OfferForce { key: key.clone() }
        }
        (OfferForce { key }, EndEvent::Force) => Closing { key: key.clone(), since_ms: now_ms },
        (Closing { .. } | OfferForce { .. }, EndEvent::AllExited) => Done,
        (Done, EndEvent::Tick) => Idle,
        (other, _) => other.clone(),
    }
}

/// The key of the row the flow is about, if any.
pub fn target(s: &EndState) -> Option<&str> {
    match s {
        EndState::Confirm { key } | EndState::Closing { key, .. } | EndState::OfferForce { key } => Some(key),
        EndState::Idle | EndState::Done => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessDeny {
    SystemPid,
    ShellProcess,
    CriticalExe,
    ElevatedTarget,
    IdentityMismatch,
}

pub const CRITICAL_SYSTEM_EXES: &[&str] = &[
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "services.exe",
    "lsass.exe",
    "smss.exe",
    "dwm.exe",
    "explorer.exe",
];

pub fn is_critical_exe(exe_or_name: &str) -> bool {
    let name = std::path::Path::new(exe_or_name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(exe_or_name);
    CRITICAL_SYSTEM_EXES.iter().any(|c| name.eq_ignore_ascii_case(c)) || is_protected(name)
}

pub struct ProcessActionPolicy;

impl ProcessActionPolicy {
    pub fn evaluate(
        target: ProcId,
        self_elevated: bool,
        target_elevated: bool,
        exe_name: &str,
        is_shell_proc: bool,
        is_critical: bool,
    ) -> Result<(), ProcessDeny> {
        if target.pid == 0 || target.pid == 4 {
            return Err(ProcessDeny::SystemPid);
        }
        if target.create_time == 0 {
            return Err(ProcessDeny::IdentityMismatch);
        }
        if is_shell_proc {
            return Err(ProcessDeny::ShellProcess);
        }
        if is_critical || is_critical_exe(exe_name) {
            return Err(ProcessDeny::CriticalExe);
        }
        if target_elevated && !self_elevated {
            return Err(ProcessDeny::ElevatedTarget);
        }
        Ok(())
    }
}

fn process_session_id_handle(h: HANDLE) -> Option<u32> {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(h, TOKEN_QUERY, &mut token).is_err() {
            return None;
        }
        let mut sid = 0u32;
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenSessionId,
            Some(&mut sid as *mut _ as _),
            size_of::<u32>() as u32,
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok.then_some(sid)
    }
}

fn current_session_id() -> Option<u32> {
    process_session_id_handle(unsafe { GetCurrentProcess() })
}

fn is_shell_pid(pid: u32) -> bool {
    let mut shell_pid = 0u32;
    unsafe { GetWindowThreadProcessId(GetShellWindow(), Some(&mut shell_pid)) };
    pid == 0 || pid == shell_pid
}

fn is_elevated_handle(h: HANDLE) -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(h, TOKEN_QUERY, &mut token).is_err() {
            return true;
        }
        let mut elev = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elev as *mut _ as _),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        !ok || elev.TokenIsElevated != 0
    }
}

fn process_image_handle(h: HANDLE) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    unsafe { QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }.ok()?;
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

/// Opens a process only if it is still the one we sampled (same creation time and session).
fn open_same(id: ProcId, access: PROCESS_ACCESS_RIGHTS) -> Option<HANDLE> {
    if id.pid == 0 || id.create_time == 0 {
        return None;
    }
    let h = unsafe { OpenProcess(access | PROCESS_QUERY_LIMITED_INFORMATION, false, id.pid) }.ok()?;
    let (mut created, mut a, mut b, mut c) = Default::default();
    let times_ok = unsafe { GetProcessTimes(h, &mut created, &mut a, &mut b, &mut c) }.is_ok();
    let same_session = match (current_session_id(), process_session_id_handle(h)) {
        (Some(cur), Some(target_sid)) => cur == target_sid,
        // If session token cannot be queried (e.g. elevated/protected target), deny unless open_same is only used for any_alive?
        // Fail closed for cross-session / inaccessible tokens when verifying identity for actions.
        (Some(_), None) => false,
        (None, _) => true,
    };
    let same = times_ok && filetime(created) == id.create_time && same_session;
    if same {
        Some(h)
    } else {
        unsafe {
            let _ = CloseHandle(h);
        }
        None
    }
}

/// Opens a verified process handle only if `ProcessActionPolicy` allows acting on it.
fn open_verified_for_action(id: ProcId, access: PROCESS_ACCESS_RIGHTS) -> Option<HANDLE> {
    let h = open_same(id, access)?;
    let self_elevated = is_elevated_handle(unsafe { GetCurrentProcess() });
    let target_elevated = is_elevated_handle(h);
    let exe_name = process_image_handle(h).unwrap_or_default();
    let allowed = ProcessActionPolicy::evaluate(
        id,
        self_elevated,
        target_elevated,
        &exe_name,
        is_shell_pid(id.pid),
        false,
    )
    .is_ok();
    if allowed {
        Some(h)
    } else {
        unsafe {
            let _ = CloseHandle(h);
        }
        None
    }
}

fn filetime(f: FILETIME) -> u64 {
    (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64
}

/// Asks every visible top-level window of these processes to close (the app
/// can still show its own "save changes?" prompt). Enforces `ProcessActionPolicy`
/// and never escalates to `TerminateProcess`. Returns how many were asked.
pub fn polite_close(procs: &[ProcId]) -> usize {
    let allowed: HashMap<u32, ProcId> = procs
        .iter()
        .copied()
        .filter_map(|id| {
            let h = open_verified_for_action(id, PROCESS_ACCESS_RIGHTS(0))?;
            unsafe {
                let _ = CloseHandle(h);
            }
            Some((id.pid, id))
        })
        .collect();
    if allowed.is_empty() {
        return 0;
    }
    struct Search<'a> {
        allowed: &'a HashMap<u32, ProcId>,
        found: Vec<(HWND, ProcId)>,
    }
    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
        let s = unsafe { &mut *(lp.0 as *mut Search<'_>) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if let Some(&id) = s.allowed.get(&pid) && unsafe { IsWindowVisible(hwnd) }.as_bool() {
            s.found.push((hwnd, id));
        }
        BOOL(1)
    }
    let mut s = Search { allowed: &allowed, found: Vec::new() };
    let mut asked = 0usize;
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut s as *mut Search<'_> as isize));
        for &(h, id) in &s.found {
            let Some(proc_h) = open_verified_for_action(id, PROCESS_ACCESS_RIGHTS(0)) else {
                continue;
            };
            let _ = CloseHandle(proc_h);
            if PostMessageW(Some(h), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0)).is_ok()
                || PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok()
            {
                asked += 1;
            }
        }
    }
    asked
}

/// Terminates the processes that pass `ProcessActionPolicy` and match our sampled identity.
pub fn force_end(procs: &[ProcId]) {
    for &id in procs {
        if let Some(h) = open_verified_for_action(id, PROCESS_TERMINATE) {
            unsafe {
                let _ = TerminateProcess(h, 1);
                let _ = CloseHandle(h);
            }
        }
    }
}

/// True while any of these processes is still running.
pub fn any_alive(procs: &[ProcId]) -> bool {
    procs.iter().any(|&id| match open_same(id, PROCESS_SYNCHRONIZE) {
        Some(h) => {
            let running = unsafe { WaitForSingleObject(h, 0) } == WAIT_TIMEOUT;
            unsafe {
                let _ = CloseHandle(h);
            }
            running
        }
        None => false,
    })
}

/// The ProcId of a running process (pid + creation time).
#[cfg(test)]
pub fn proc_id(pid: u32) -> Option<ProcId> {
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let (mut created, mut a, mut b, mut c) = Default::default();
    let ok = unsafe { GetProcessTimes(h, &mut created, &mut a, &mut b, &mut c) }.is_ok();
    unsafe {
        let _ = CloseHandle(h);
    }
    ok.then(|| ProcId { pid, create_time: filetime(created) })
}

pub fn open_task_manager() {
    unsafe { ShellExecuteW(None, w!("open"), w!("taskmgr.exe"), None, None, SW_SHOWNORMAL) };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn closing(at: u64) -> EndState {
        EndState::Closing { key: "notepad.exe".into(), since_ms: at }
    }

    #[test]
    fn request_then_confirm_enters_closing() {
        let s = end_step(&EndState::Idle, EndEvent::Request("notepad.exe".into()), 0);
        assert_eq!(s, EndState::Confirm { key: "notepad.exe".into() });
        assert_eq!(end_step(&s, EndEvent::Confirm, 500), closing(500));
    }

    #[test]
    fn closing_offers_force_after_3s() {
        assert_eq!(end_step(&closing(1000), EndEvent::Tick, 3999), closing(1000));
        assert_eq!(end_step(&closing(1000), EndEvent::Tick, 4000), EndState::OfferForce { key: "notepad.exe".into() });
    }

    #[test]
    fn force_restarts_the_wait() {
        let offer = EndState::OfferForce { key: "notepad.exe".into() };
        assert_eq!(end_step(&offer, EndEvent::Force, 9000), closing(9000));
    }

    #[test]
    fn all_exited_finishes() {
        assert_eq!(end_step(&closing(0), EndEvent::AllExited, 10), EndState::Done);
        let offer = EndState::OfferForce { key: "notepad.exe".into() };
        assert_eq!(end_step(&offer, EndEvent::AllExited, 10), EndState::Done);
        assert_eq!(end_step(&EndState::Done, EndEvent::Tick, 20), EndState::Idle);
    }

    #[test]
    fn cancel_returns_idle_from_any_state() {
        let states = [
            EndState::Idle,
            EndState::Confirm { key: "a".into() },
            closing(0),
            EndState::OfferForce { key: "a".into() },
            EndState::Done,
        ];
        for s in states {
            assert_eq!(end_step(&s, EndEvent::Cancel, 1), EndState::Idle, "{s:?}");
        }
    }

    #[test]
    fn request_for_other_row_resets() {
        let s = end_step(&closing(0), EndEvent::Request("chrome.exe".into()), 5);
        assert_eq!(s, EndState::Confirm { key: "chrome.exe".into() });
    }

    #[test]
    fn stray_events_leave_state_alone() {
        assert_eq!(end_step(&EndState::Idle, EndEvent::Confirm, 0), EndState::Idle);
        assert_eq!(end_step(&EndState::Idle, EndEvent::AllExited, 0), EndState::Idle);
        let c = EndState::Confirm { key: "a".into() };
        assert_eq!(end_step(&c, EndEvent::Force, 0), c);
    }

    #[test]
    fn process_action_policy_denies_system_critical_elevated_and_stale_identity() {
        let normal = ProcId { pid: 1234, create_time: 999 };
        assert_eq!(ProcessActionPolicy::evaluate(ProcId { pid: 0, create_time: 999 }, true, false, "app.exe", false, false), Err(ProcessDeny::SystemPid));
        assert_eq!(ProcessActionPolicy::evaluate(ProcId { pid: 4, create_time: 999 }, true, false, "app.exe", false, false), Err(ProcessDeny::SystemPid));
        assert_eq!(ProcessActionPolicy::evaluate(ProcId { pid: 1234, create_time: 0 }, true, false, "app.exe", false, false), Err(ProcessDeny::IdentityMismatch));
        assert_eq!(ProcessActionPolicy::evaluate(normal, true, false, "app.exe", true, false), Err(ProcessDeny::ShellProcess));
        assert_eq!(ProcessActionPolicy::evaluate(normal, true, false, "app.exe", false, true), Err(ProcessDeny::CriticalExe));

        for critical in ["csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe", "smss.exe", "dwm.exe", "explorer.exe", "goat.exe"] {
            let full = format!(r"C:\Windows\System32\{}", critical.to_uppercase());
            assert_eq!(ProcessActionPolicy::evaluate(normal, true, false, &full, false, false), Err(ProcessDeny::CriticalExe), "{critical}");
        }

        assert_eq!(ProcessActionPolicy::evaluate(normal, false, true, "app.exe", false, false), Err(ProcessDeny::ElevatedTarget));
        assert_eq!(ProcessActionPolicy::evaluate(normal, true, true, "app.exe", false, false), Ok(()));
        assert_eq!(ProcessActionPolicy::evaluate(normal, false, false, "app.exe", false, false), Ok(()));

        // Stale create_time on current PID must be rejected by open_verified_for_action.
        let mut me = proc_id(unsafe { windows::Win32::System::Threading::GetCurrentProcessId() }).expect("self proc_id");
        me.create_time ^= 1;
        assert!(open_verified_for_action(me, PROCESS_TERMINATE).is_none());
        assert_eq!(polite_close(&[ProcId { pid: 4, create_time: 1 }]), 0);
    }

    /// Real processes: a polite close ends Notepad (no unsaved text), and a
    /// windowless process needs (and gets) a force end. Run with --ignored.
    #[test]
    #[ignore]
    fn live_polite_and_forced_end() {
        use std::process::Command;
        use std::time::Duration;
        let id = |child: &std::process::Child| proc_id(child.id()).expect("process times");

        let mut np = Command::new("notepad.exe").spawn().unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        // Modern Notepad hands off to a packaged process; find its window owner too.
        let n = polite_close(&[id(&np)]);
        let _ = np.wait();
        println!("asked {n} notepad window(s)");

        let mut ping = Command::new("ping.exe").args(["-n", "60", "127.0.0.1"]).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let pid = id(&ping);
        assert_eq!(polite_close(&[pid]), 0, "a console child has no window of its own");
        assert!(any_alive(&[pid]));
        force_end(&[pid]);
        let _ = ping.wait();
        assert!(!any_alive(&[pid]));
        // A stale ProcId (same pid, other creation time) is never touched.
        assert!(!any_alive(&[ProcId { pid: pid.pid, create_time: 1 }]));
    }
}
