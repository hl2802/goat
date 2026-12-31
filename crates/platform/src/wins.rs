//! Open windows: which there are, whose they are, and what can be done with them.
use crate::image::{self, Pixels};
use crate::util::{file_stem, hwnd, id, process_path, reg_keys, reg_text, text};
use crate::Post;
use goat_core::layout::{land, CornerSuppression, ShowDesktopEntry};
use goat_core::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::RemoteDesktop::{WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfoEx, WTSINFOEXW, WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Win {
    pub hwnd: isize,
    pub title: String,
    /// The app's own id if it has one.
    pub aumid: String,
    pub exe: String,
    pub pid: u32,
    pub minimized: bool,
    pub monitor: isize,
}

#[derive(Clone)]
struct Owner {
    aumid: String,
    exe: String,
    pid: u32,
}

/// Remembers who owns which window, so listing them is cheap.
#[derive(Default)]
pub struct Lister {
    owners: RefCell<HashMap<isize, Owner>>,
}

fn class(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}
fn cloaked(h: HWND) -> bool {
    let mut v = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut v as *mut _ as _, 4);
    }
    v != 0
}
pub fn title(h: isize) -> String {
    let mut b = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd(h), &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

/// A transparent window that lets clicks through.
fn click_through(ex: WINDOW_EX_STYLE) -> bool {
    ex.contains(WS_EX_TRANSPARENT | WS_EX_LAYERED)
}
/// Overlays that never take focus or clicks do not count as full-screen apps.
fn overlay_style(ex: WINDOW_EX_STYLE) -> bool {
    click_through(ex) || ex.contains(WS_EX_NOACTIVATE)
}

/// Would the taskbar show it?
fn on_taskbar(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return false;
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32);
        if click_through(ex) {
            return false;
        }
        let forced = ex.contains(WS_EX_APPWINDOW);
        if !forced && (ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_NOACTIVATE) || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid())) {
            return false;
        }
        // Apps may ask the taskbar to leave a window out.
        if !GetPropW(h, w!("ITaskList_Deleted")).is_invalid() || cloaked(h) {
            return false;
        }
        !matches!(class(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
    }
}

fn window_aumid(h: HWND) -> Option<String> {
    unsafe {
        let s: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
        let v = s.GetValue(&PKEY_AppUserModel_ID).ok()?;
        let t = v.to_string();
        (!t.is_empty()).then_some(t)
    }
}
fn process_aumid(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut b, mut n) = ([0u16; 256], 256u32);
        let r = GetApplicationUserModelId(p, &mut n, Some(PWSTR(b.as_mut_ptr())));
        let _ = CloseHandle(p);
        r.is_ok().then(|| text(&b))
    }
}
fn effective_pid(h: HWND) -> u32 {
    unsafe {
        let mut p = pid(h);
        // Store apps live inside a frame that belongs to someone else.
        if class(h) == "ApplicationFrameWindow" {
            if let Ok(c) = FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), None) {
                let inner = pid(c);
                if inner != 0 {
                    p = inner;
                }
            }
        }
        p
    }
}
fn owner_of(h: HWND) -> Owner {
    let pid = effective_pid(h);
    Owner { aumid: window_aumid(h).or_else(|| process_aumid(pid)).unwrap_or_default(), exe: process_path(pid).unwrap_or_default(), pid }
}

impl Lister {
    /// Front to back.
    pub fn list(&self) -> Vec<Win> {
        unsafe extern "system" fn add(h: HWND, l: LPARAM) -> BOOL {
            unsafe { (*(l.0 as *mut Vec<HWND>)).push(h) };
            true.into()
        }
        let mut all: Vec<HWND> = Vec::with_capacity(256);
        unsafe {
            let _ = EnumWindows(Some(add), LPARAM(&mut all as *mut _ as isize));
        }
        let mut owners = self.owners.borrow_mut();
        let out: Vec<Win> = all
            .into_iter()
            .filter(|h| on_taskbar(*h))
            .filter_map(|h| {
                let t = title(id(h));
                if t.is_empty() {
                    return None;
                }
                let o = owners.entry(id(h)).or_insert_with(|| owner_of(h)).clone();
                let monitor = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST).0 as isize };
                Some(Win { hwnd: id(h), title: t, aumid: o.aumid, exe: o.exe, pid: o.pid, minimized: unsafe { IsIconic(h).as_bool() }, monitor })
            })
            .collect();
        let live: std::collections::HashSet<isize> = out.iter().map(|w| w.hwnd).collect();
        owners.retain(|h, _| live.contains(h));
        out
    }
}

/// The icon a window shows for itself. It may have to answer first, so not for the thread of the interface.
pub fn icon(h: isize) -> Option<Pixels> {
    let w = hwnd(h);
    let asked = |kind: u32| unsafe {
        let mut out = 0usize;
        SendMessageTimeoutW(w, WM_GETICON, WPARAM(kind as usize), LPARAM(0), SMTO_ABORTIFHUNG, 300, Some(&mut out));
        out
    };
    let of_class = |i| unsafe { GetClassLongPtrW(w, i) };
    // These belong to the window and are not ours to destroy.
    let read = |i: usize| (i != 0).then(|| image::from_hicon(HICON(i as _))).flatten();
    let own = [ICON_BIG, ICON_SMALL2, ICON_SMALL].into_iter().find_map(|k| read(asked(k)));
    own.or_else(|| [GCLP_HICON, GCLP_HICONSM].into_iter().find_map(|i| read(of_class(i)))).map(image::trim)
}

pub fn foreground() -> isize {
    unsafe { id(GetForegroundWindow()) }
}
/// Does the program in front show a menu? `known` are the windows on the taskbar, which are none.
pub fn menu_of(process: u32, known: impl Fn(isize) -> bool) -> bool {
    let h = foreground();
    if process == 0 || pid(hwnd(h)) != process {
        return false;
    }
    unsafe {
        // An ordinary menu belongs to a window that stays hidden, others are a window themselves.
        let mut i = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let open = GetGUIThreadInfo(GetWindowThreadProcessId(hwnd(h), None), &mut i).is_ok() && (i.flags & (GUI_INMENUMODE | GUI_POPUPMENUMODE)).0 != 0;
        open || !known(h) && IsWindowVisible(hwnd(h)).as_bool() && !IsIconic(hwnd(h)).as_bool()
    }
}
/// The window itself, or the main one if it is a dialog of it.
pub fn root_owner(h: isize) -> isize {
    unsafe { id(GetAncestor(hwnd(h), GA_ROOTOWNER)) }
}
pub fn pid(h: HWND) -> u32 {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
    p
}
pub fn exists(h: isize) -> bool {
    unsafe { IsWindow(Some(hwnd(h))).as_bool() }
}
pub fn activate(h: isize) {
    unsafe {
        let w = hwnd(h);
        // Windows refuses this for programs that run as administrator, but lets us switch to them,
        // which brings them back as well.
        if IsIconic(w).as_bool() && !ShowWindowAsync(w, SW_RESTORE).as_bool() {
            crate::util::foreground(w);
            SwitchToThisWindow(w, true);
        }
    }
    front(h);
}
/// Give it the keyboard, whatever state it is in.
pub fn front(h: isize) {
    // Bring its open dialog, if there is one.
    crate::util::foreground(unsafe { GetLastActivePopup(hwnd(h)) });
}

/// Let whoever wants to come to the front, as far as this is ours to give.
pub fn let_forward() {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
}

/// Where a window ends up when it is dropped somewhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landing {
    pub monitor: isize,
    /// What will be seen of it, on the desktop.
    pub seen: Rect,
    /// Its real place, which includes the invisible edges that are there to be grabbed.
    place: Rect,
    maximized: bool,
}
fn from(r: RECT) -> Rect {
    rect(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32)
}
/// Where window `h` goes when it is dropped at that point of the desktop. A maximised one stays
/// maximised and a full-screen one full-screen, so on the screen they are on they go nowhere.
/// Others keep their size.
pub fn landing(h: isize, x: i32, y: i32) -> Option<Landing> {
    unsafe {
        let w = hwnd(h);
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(w, &mut p).ok()?;
        let info = |m: HMONITOR| {
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(m, &mut i).as_bool().then_some(i)
        };
        let dpi = |m: HMONITOR| {
            let (mut x, mut y) = (96, 96);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            x as f32
        };
        let (was, to) = (MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST));
        let (old, new) = (info(was)?, info(to)?);
        let hidden = IsIconic(w).as_bool();
        let maximized = IsZoomed(w).as_bool() || hidden && p.flags.contains(WPF_RESTORETOMAXIMIZED);
        if maximized && !hidden && was == to {
            return None;
        }
        let mut place = from(p.rcNormalPosition);
        let mut edges = [0.0; 4];
        if !hidden && !maximized {
            let mut r = RECT::default();
            GetWindowRect(w, &mut r).ok()?;
            place = from(r);
            if r == old.rcMonitor {
                let all = from(new.rcMonitor);
                return (was != to).then_some(Landing { monitor: id_of(to), seen: all, place: all, maximized });
            }
            let mut q = RECT::default();
            if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, size_of::<RECT>() as u32).is_ok() {
                edges = [q.left - r.left, q.top - r.top, r.right - q.right, r.bottom - q.bottom].map(|e| e.max(0) as f32);
            }
        }
        let k = dpi(to) / dpi(was);
        let [l, t, r, b] = edges;
        let seen = land(((place.w - l - r) * k, (place.h - t - b) * k), (x as f32, y as f32), from(new.rcWork));
        let place = rect(seen.x - l * k, seen.y - t * k, seen.w + (l + r) * k, seen.h + (t + b) * k);
        Some(Landing { monitor: id_of(to), seen: if maximized { from(new.rcWork) } else { seen }, place, maximized })
    }
}
/// Move it there. `false` when Windows does not allow it, because the program
/// runs as administrator. A program that hangs moves when it is back.
pub fn move_to(h: isize, l: &Landing) -> bool {
    if !is_window_alive(h) || shell_overlay(h) {
        return false;
    }
    let w = hwnd(h);
    let owner_pid = pid(w);
    let inner_pid = effective_pid(w);
    if !ProcessActionPolicy::allows_pid(owner_pid)
        || (inner_pid != owner_pid && !ProcessActionPolicy::allows_pid(inner_pid))
    {
        return false;
    }
    unsafe {
        let r = l.place;
        if IsIconic(w).as_bool() || IsZoomed(w).as_bool() {
            let p = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                flags: WPF_ASYNCWINDOWPLACEMENT,
                showCmd: SW_SHOWNOACTIVATE.0 as u32,
                rcNormalPosition: RECT { left: r.x as i32, top: r.y as i32, right: r.right() as i32, bottom: r.bottom() as i32 },
                ..Default::default()
            };
            if SetWindowPlacement(w, &p).is_err() {
                return false;
            }
        }
        // On a screen with another scale it changes its size by itself, so it is told twice.
        for _ in 0..2 {
            if SetWindowPos(w, None, r.x as i32, r.y as i32, r.w as i32, r.h as i32, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS).is_err() {
                return false;
            }
        }
        if l.maximized {
            let _ = ShowWindowAsync(w, SW_MAXIMIZE);
        }
        true
    }
}
fn id_of(m: HMONITOR) -> isize {
    m.0 as isize
}
pub fn minimize(h: isize) {
    unsafe {
        // A program that runs as administrator does not take this from us, but it does take the command of its own menu.
        if !ShowWindowAsync(hwnd(h), SW_MINIMIZE).as_bool() {
            let _ = PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
        }
    }
}
/// Win+Up and Win+Down, for a window that has the buttons for it.
pub fn resize(h: isize, up: bool) {
    unsafe {
        let w = hwnd(h);
        let style = GetWindowLongW(w, GWL_STYLE) as u32;
        let (needs, to) = match (up, IsZoomed(w).as_bool()) {
            (true, _) => (WS_MAXIMIZEBOX, SW_MAXIMIZE),
            (false, true) => (WS_MAXIMIZEBOX, SW_RESTORE),
            (false, false) => (WS_MINIMIZEBOX, SW_MINIMIZE),
        };
        if style & needs.0 != 0 {
            let _ = ShowWindowAsync(w, to);
        }
    }
}
pub fn is_window_alive(h: isize) -> bool {
    h != 0 && unsafe { IsWindow(Some(hwnd(h))).as_bool() }
}

/// Returns `true` for invalid, cloaked, or display-affinity-protected windows (DRM/capture-excluded).
pub fn protected(h: isize) -> bool {
    if !is_window_alive(h) {
        return true;
    }
    let w = hwnd(h);
    if cloaked(w) {
        return true;
    }
    let mut affinity = 0u32;
    unsafe { GetWindowDisplayAffinity(w, &mut affinity).is_ok() && affinity != WDA_NONE.0 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VirtualDesktopInfo {
    pub on_current: bool,
    pub desktop_id: [u8; 16],
}

fn guid_to_bytes(g: GUID) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&g.data1.to_le_bytes());
    out[4..6].copy_from_slice(&g.data2.to_le_bytes());
    out[6..8].copy_from_slice(&g.data3.to_le_bytes());
    out[8..16].copy_from_slice(&g.data4);
    out
}

struct ComStaGuard(bool);
impl Drop for ComStaGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// Queries the public `IVirtualDesktopManager` interface for `h` without undocumented COM.
pub fn virtual_desktop(h: isize) -> Option<VirtualDesktopInfo> {
    if !is_window_alive(h) {
        return None;
    }
    let _com = ComStaGuard(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok());
    unsafe {
        let mgr: IVirtualDesktopManager = CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_INPROC_SERVER).ok()?;
        let w = hwnd(h);
        let on_current = mgr.IsWindowOnCurrentVirtualDesktop(w).ok()?.as_bool();
        let desktop_id = guid_to_bytes(mgr.GetWindowDesktopId(w).ok()?);
        Some(VirtualDesktopInfo { on_current, desktop_id })
    }
}

/// Queries `IsWindowOnCurrentVirtualDesktop` for a slice of windows while acquiring COM and
/// `IVirtualDesktopManager` once.
pub fn virtual_desktop_batch(hwnds: &[isize]) -> HashMap<isize, bool> {
    let mut out = HashMap::new();
    if hwnds.is_empty() {
        return out;
    }
    let _com = ComStaGuard(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok());
    let Ok(mgr): Result<IVirtualDesktopManager> = (unsafe { CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_INPROC_SERVER) }) else {
        return out;
    };
    out.reserve(hwnds.len());
    for &h in hwnds {
        if !is_window_alive(h) {
            continue;
        }
        if let Ok(on_current) = unsafe { mgr.IsWindowOnCurrentVirtualDesktop(hwnd(h)) } {
            out.insert(h, on_current.as_bool());
        }
    }
    out
}

pub fn eligible_to_snap(h: isize) -> bool {
    if !is_window_alive(h) {
        return false;
    }
    let w = hwnd(h);
    if cloaked(w) || protected(h) || shell_overlay(h) || fullscreen(h).is_some() || !on_taskbar(w) {
        return false;
    }
    let style = WINDOW_STYLE(unsafe { GetWindowLongW(w, GWL_STYLE) } as u32);
    if style.contains(WS_CHILD) || style.contains(WS_DISABLED) || !style.contains(WS_THICKFRAME) {
        return false;
    }
    ProcessActionPolicy::allows_pid(effective_pid(w))
}

fn window_edges(w: HWND) -> [f32; 4] {
    unsafe {
        if IsIconic(w).as_bool() || IsZoomed(w).as_bool() {
            return [0.0; 4];
        }
        let mut r = RECT::default();
        let mut q = RECT::default();
        if GetWindowRect(w, &mut r).is_ok() && DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, size_of::<RECT>() as u32).is_ok() {
            return [q.left - r.left, q.top - r.top, r.right - q.right, r.bottom - q.bottom].map(|e| e.max(0) as f32);
        }
    }
    [0.0; 4]
}

fn monitor_dpi(m: HMONITOR) -> u32 {
    let (mut x, mut y) = (96u32, 96u32);
    unsafe {
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    }
    x
}

pub fn window_seen_rect(h: isize) -> Option<Rect> {
    if !is_window_alive(h) {
        return None;
    }
    let w = hwnd(h);
    unsafe {
        let mut q = RECT::default();
        if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, size_of::<RECT>() as u32).is_ok() || GetWindowRect(w, &mut q).is_ok() {
            Some(from(q))
        } else {
            None
        }
    }
}

fn apply_seen_rect(w: HWND, target_seen: Rect) -> bool {
    if !target_seen.x.is_finite()
        || !target_seen.y.is_finite()
        || !target_seen.w.is_finite()
        || !target_seen.h.is_finite()
        || target_seen.w <= 0.0
        || target_seen.h <= 0.0
    {
        return false;
    }
    if hung(id(w)) {
        return false;
    }
    unsafe {
        let was_mon = MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST);
        let to_rect = RECT {
            left: target_seen.x.round() as i32,
            top: target_seen.y.round() as i32,
            right: target_seen.right().round() as i32,
            bottom: target_seen.bottom().round() as i32,
        };
        let to_mon = MonitorFromRect(&to_rect, MONITOR_DEFAULTTONEAREST);
        let passes = if monitor_dpi(was_mon) != monitor_dpi(to_mon) { 2 } else { 1 };
        for _ in 0..passes {
            let [l, t, r, b] = window_edges(w);
            let place = rect(target_seen.x - l, target_seen.y - t, target_seen.w + l + r, target_seen.h + t + b);
            if SetWindowPos(
                w,
                None,
                place.x.round() as i32,
                place.y.round() as i32,
                place.w.round() as i32,
                place.h.round() as i32,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
            .is_err()
            {
                return false;
            }
        }
        true
    }
}

pub fn snap_window(h: isize, target_seen: Rect) -> Option<(Rect, Rect)> {
    if !eligible_to_snap(h) {
        return None;
    }
    let w = hwnd(h);
    let pre_seen = if unsafe { IsIconic(w).as_bool() } {
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        if unsafe { GetWindowPlacement(w, &mut p).is_ok() } {
            from(p.rcNormalPosition)
        } else {
            window_seen_rect(h)?
        }
    } else {
        window_seen_rect(h)?
    };
    unsafe {
        if IsZoomed(w).as_bool() || IsIconic(w).as_bool() {
            let _ = ShowWindow(w, SW_RESTORE);
        }
    }
    if !apply_seen_rect(w, target_seen) {
        return None;
    }
    let applied_seen = window_seen_rect(h).unwrap_or(target_seen);
    Some((pre_seen, applied_seen))
}

pub fn restore_window_rect(h: isize, target_seen: Rect) -> bool {
    if !is_window_alive(h) || protected(h) || shell_overlay(h) {
        return false;
    }
    let w = hwnd(h);
    if !ProcessActionPolicy::allows_pid(effective_pid(w)) {
        return false;
    }
    unsafe {
        if IsZoomed(w).as_bool() || IsIconic(w).as_bool() {
            let _ = ShowWindow(w, SW_RESTORE);
        }
    }
    apply_seen_rect(w, target_seen)
}

pub fn is_topmost(h: isize) -> bool {
    if !is_window_alive(h) {
        return false;
    }
    let ex = WINDOW_EX_STYLE(unsafe { GetWindowLongW(hwnd(h), GWL_EXSTYLE) } as u32);
    ex.contains(WS_EX_TOPMOST)
}

pub fn set_topmost(h: isize, on: bool) -> bool {
    if !is_window_alive(h) || shell_overlay(h) {
        return false;
    }
    let w = hwnd(h);
    if !ProcessActionPolicy::allows_pid(effective_pid(w)) {
        return false;
    }
    let insert_after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
    unsafe { SetWindowPos(w, Some(insert_after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE).is_ok() }
}

fn window_process_identity(w: HWND) -> Option<crate::util::ProcessIdentity> {
    crate::util::process_identity(effective_pid(w))
}

pub fn collect_show_desktop_targets() -> Vec<ShowDesktopEntry> {
    unsafe extern "system" fn add(h: HWND, l: LPARAM) -> BOOL {
        unsafe { (*(l.0 as *mut Vec<HWND>)).push(h) };
        true.into()
    }
    let mut all: Vec<HWND> = Vec::with_capacity(256);
    unsafe {
        let _ = EnumWindows(Some(add), LPARAM(&mut all as *mut _ as isize));
    }
    let mut out = Vec::new();
    for w in all {
        let h = id(w);
        if !on_taskbar(w) || unsafe { IsIconic(w).as_bool() } || protected(h) || shell_overlay(h) || title(h).is_empty() {
            continue;
        }
        let Some(ident) = window_process_identity(w) else {
            continue;
        };
        if !ProcessActionPolicy::allows_identity(ident) {
            continue;
        }
        out.push(ShowDesktopEntry { hwnd: h, pid: ident.pid, create_time: ident.create_time });
    }
    out
}

pub fn minimize_show_desktop_targets(targets: &[ShowDesktopEntry]) -> Vec<ShowDesktopEntry> {
    let mut minimized = Vec::new();
    for &entry in targets {
        if !is_window_alive(entry.hwnd) || protected(entry.hwnd) || shell_overlay(entry.hwnd) {
            continue;
        }
        let w = hwnd(entry.hwnd);
        if unsafe { IsIconic(w).as_bool() } {
            continue;
        }
        let Some(ident) = window_process_identity(w) else {
            continue;
        };
        if ident.pid != entry.pid || ident.create_time != entry.create_time || !ProcessActionPolicy::allows_identity(ident) {
            continue;
        }
        if let Some(handle) = crate::util::open_verified(ident, PROCESS_QUERY_LIMITED_INFORMATION) {
            unsafe {
                let _ = CloseHandle(handle);
            }
        } else {
            continue;
        }
        minimize(entry.hwnd);
        minimized.push(entry);
    }
    minimized
}

pub fn restore_show_desktop_targets(targets: &[ShowDesktopEntry]) -> usize {
    let mut restored = 0usize;
    for &entry in targets {
        if !is_window_alive(entry.hwnd) || shell_overlay(entry.hwnd) {
            continue;
        }
        let w = hwnd(entry.hwnd);
        if !unsafe { IsIconic(w).as_bool() } {
            continue;
        }
        let Some(ident) = window_process_identity(w) else {
            continue;
        };
        if ident.pid != entry.pid || ident.create_time != entry.create_time || !ProcessActionPolicy::allows_identity(ident) {
            continue;
        }
        let ok = unsafe { ShowWindowAsync(w, SW_RESTORE).as_bool() || PostMessageW(Some(w), WM_SYSCOMMAND, WPARAM(SC_RESTORE as usize), LPARAM(0)).is_ok() };
        if ok {
            restored += 1;
        }
    }
    restored
}

fn is_session_locked() -> bool {
    unsafe {
        let mut ptr = PWSTR::null();
        let mut bytes = 0u32;
        if WTSQuerySessionInformationW(Some(WTS_CURRENT_SERVER_HANDLE), WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut ptr, &mut bytes).is_err() {
            return false;
        }
        let locked = if !ptr.is_null() && bytes as usize >= size_of::<WTSINFOEXW>() {
            let info = &*(ptr.0 as *const WTSINFOEXW);
            info.Level == 1 && info.Data.WTSInfoExLevel1.SessionFlags == WTS_SESSIONSTATE_LOCK as i32
        } else {
            false
        };
        if !ptr.is_null() {
            WTSFreeMemory(ptr.0 as _);
        }
        locked
    }
}

fn is_secure_desktop() -> bool {
    type OpenInputDesktopFn = unsafe extern "system" fn(u32, i32, u32) -> HANDLE;
    type CloseDesktopFn = unsafe extern "system" fn(HANDLE) -> i32;
    type GetUserObjectInformationWFn = unsafe extern "system" fn(HANDLE, u32, *mut core::ffi::c_void, u32, *mut u32) -> i32;

    const DF_ALLOWOTHERACCOUNTHOOK: u32 = 0x0001;
    const DESKTOP_READOBJECTS: u32 = 0x0001;
    const UOI_NAME: u32 = 2;

    unsafe {
        let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else {
            return false;
        };
        let (Some(open_fn), Some(close_fn), Some(info_fn)) = (
            GetProcAddress(user32, s!("OpenInputDesktop")),
            GetProcAddress(user32, s!("CloseDesktop")),
            GetProcAddress(user32, s!("GetUserObjectInformationW")),
        ) else {
            return false;
        };
        let open_input: OpenInputDesktopFn = std::mem::transmute(open_fn);
        let close_desktop: CloseDesktopFn = std::mem::transmute(close_fn);
        let get_info: GetUserObjectInformationWFn = std::mem::transmute(info_fn);

        let desk = open_input(DF_ALLOWOTHERACCOUNTHOOK, 0, DESKTOP_READOBJECTS);
        if desk.is_invalid() {
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        let mut buf = [0u16; 128];
        let mut needed = 0u32;
        let ok = get_info(desk, UOI_NAME, buf.as_mut_ptr() as _, (buf.len() * 2) as u32, &mut needed) != 0;
        let _ = close_desktop(desk);
        if !ok {
            return false;
        }
        let name = crate::util::text(&buf);
        !name.eq_ignore_ascii_case("Default")
    }
}

pub fn corner_suppression(foreground_hwnd: isize) -> CornerSuppression {
    let mut clip = RECT::default();
    let cursor_confined = unsafe {
        if GetClipCursor(&mut clip).is_ok() {
            let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
            let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
            vw > 0 && vh > 0 && (clip.left > vx || clip.top > vy || clip.right < vx + vw || clip.bottom < vy + vh)
        } else {
            false
        }
    };
    CornerSuppression {
        fullscreen: fullscreen(foreground_hwnd).is_some(),
        cursor_confined,
        rdp_locked: unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 } || is_session_locked(),
        secure_desktop: is_secure_desktop(),
    }
}

/// Politely asks a window to close (`WM_SYSCOMMAND(SC_CLOSE)`, falling back to `WM_CLOSE` if posting fails).
/// Enforces `ProcessActionPolicy` first and never escalates silently to `TerminateProcess`.
pub fn close(h: isize) -> bool {
    if !is_window_alive(h) {
        return false;
    }
    let w = hwnd(h);
    let mut owner_pid = pid(w);
    if !ProcessActionPolicy::allows_pid(owner_pid) {
        return false;
    }
    if class(w) == "ApplicationFrameWindow" {
        if let Ok(inner) = unsafe { FindWindowExW(Some(w), None, w!("Windows.UI.Core.CoreWindow"), None) } {
            let inner_pid = pid(inner);
            if inner_pid != 0 && inner_pid != owner_pid && !ProcessActionPolicy::allows_pid(inner_pid) {
                return false;
            }
            owner_pid = inner_pid;
        }
    }
    if owner_pid == 0 {
        return false;
    }
    unsafe {
        PostMessageW(Some(w), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0)).is_ok()
            || PostMessageW(Some(w), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok()
    }
}
pub fn hung(h: isize) -> bool {
    unsafe { IsHungAppWindow(hwnd(h)).as_bool() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcessTarget {
    pub pid: u32,
    pub create_time: u64,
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
    CRITICAL_SYSTEM_EXES.iter().any(|c| name.eq_ignore_ascii_case(c))
}

pub struct ProcessActionPolicy;

impl ProcessActionPolicy {
    pub fn evaluate(
        target: ProcessTarget,
        self_elevated: bool,
        target_elevated: bool,
        exe_name: &str,
        is_shell_proc: bool,
        is_critical: bool,
    ) -> std::result::Result<(), ProcessDeny> {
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

    pub fn allows_identity(identity: crate::util::ProcessIdentity) -> bool {
        let self_elevated = elevated(unsafe { GetCurrentProcessId() });
        let target_elevated = elevated(identity.pid);
        let exe_name = process_path(identity.pid).unwrap_or_default();
        let target = ProcessTarget { pid: identity.pid, create_time: identity.create_time };
        Self::evaluate(target, self_elevated, target_elevated, &exe_name, is_shell(identity.pid), false).is_ok()
    }

    pub fn allows_pid(pid: u32) -> bool {
        let Some(identity) = crate::util::process_identity(pid) else {
            return false;
        };
        Self::allows_identity(identity)
    }
}

/// The process that draws the desktop.
pub fn is_shell(pid: u32) -> bool {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(GetShellWindow(), Some(&mut p)) };
    pid == 0 || pid == p
}
/// End a program safely, enforcing `ProcessActionPolicy` and verifying `ProcessIdentity`.
pub fn end_task(pid: u32) -> bool {
    let Some(id) = crate::util::process_identity(pid) else { return false };
    end_verified(id)
}
/// End a specific process instance after verifying policy and `ProcessIdentity` (`open_verified`).
pub fn end_verified(id: crate::util::ProcessIdentity) -> bool {
    if !ProcessActionPolicy::allows_identity(id) {
        return false;
    }
    unsafe {
        let Some(p) = crate::util::open_verified(id, PROCESS_TERMINATE) else { return false };
        let r = TerminateProcess(p, 1).is_ok();
        let _ = CloseHandle(p);
        r
    }
}
/// Terminates a verified process (allows explicit `RestartExplorer` while still denying PID 0/4,
/// non-explorer critical system processes, and PID reuse).
pub fn end(pid: u32) -> bool {
    if pid == 0 || pid == 4 {
        return false;
    }
    let Some(id) = crate::util::process_identity(pid) else { return false };
    let exe = process_path(pid).unwrap_or_default();
    let file = std::path::Path::new(&exe).file_name().and_then(|s| s.to_str()).unwrap_or(&exe);
    if is_critical_exe(file) && !file.eq_ignore_ascii_case("explorer.exe") {
        return false;
    }
    unsafe {
        let Some(p) = crate::util::open_verified(id, PROCESS_TERMINATE) else { return false };
        let r = TerminateProcess(p, 1).is_ok();
        let _ = CloseHandle(p);
        r
    }
}
pub fn elevated(pid: u32) -> bool {
    use windows::Win32::Security::*;
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return true };
        let mut t = HANDLE::default();
        let mut e = TOKEN_ELEVATION::default();
        let mut n = 0;
        let ok = OpenProcessToken(p, TOKEN_QUERY, &mut t).is_ok() && GetTokenInformation(t, TokenElevation, Some(&mut e as *mut _ as _), size_of::<TOKEN_ELEVATION>() as u32, &mut n).is_ok();
        let _ = CloseHandle(t);
        let _ = CloseHandle(p);
        !ok || e.TokenIsElevated != 0
    }
}

fn is_fullscreen_window(class: &str, style: WINDOW_STYLE, zoomed: bool, r: RECT, q: RECT) -> bool {
    if matches!(class, "Progman" | "WorkerW" | "Shell_TrayWnd" | "XamlExplorerHostIslandWindow" | "IslandWindow" | "Windows.UI.Core.CoreWindow" | "ForegroundStaging" | "MultitaskingViewFrame") {
        return false;
    }
    // Programs that draw their own title bar clear `WS_CAPTION`, or resize to `rcWork` without
    // `WS_MAXIMIZE`, and while the taskbar is hidden `rcWork` is the whole screen.
    // Being maximised alone says nothing: a browser that was maximised still is while it plays a video in full
    // screen, but it has taken its frame off.
    let resizable = style.contains(WS_THICKFRAME);
    let maximised = zoomed || style.contains(WS_MAXIMIZE);
    if maximised && (resizable || style.contains(WS_CAPTION)) || resizable && !style.contains(WS_POPUP) {
        return false;
    }
    r.left <= q.left && r.top <= q.top && r.right >= q.right && r.bottom >= q.bottom
}

/// The monitor a window covers completely, taskbar area included.
pub fn fullscreen(h: isize) -> Option<isize> {
    unsafe {
        let w = hwnd(h);
        if h == 0 || !IsWindowVisible(w).as_bool() || cloaked(w) {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(w, Some(&mut pid));
        if pid == GetCurrentProcessId() {
            return None;
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongW(w, GWL_EXSTYLE) as u32);
        if overlay_style(ex) {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(w, &mut r).ok()?;
        let m = MonitorFromWindow(w, MONITOR_DEFAULTTONULL);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(m, &mut i).as_bool() {
            return None;
        }
        let style = WINDOW_STYLE(GetWindowLongW(w, GWL_STYLE) as u32);
        is_fullscreen_window(&class(w), style, IsZoomed(w).as_bool(), r, i.rcMonitor).then_some(m.0 as isize)
    }
}
/// Does what is visible of a window reach into this part of a monitor (`left, top, right, bottom`)?
pub fn reaches(h: isize, monitor: isize, (l, t, r, b): (i32, i32, i32, i32)) -> bool {
    unsafe {
        let w = hwnd(h);
        // A maximised window hangs a little over the edges, into the next monitor.
        if IsZoomed(w).as_bool() && MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST).0 as isize != monitor {
            return false;
        }
        let mut q = RECT::default();
        // Without the invisible edges that are there to be grabbed.
        if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, size_of::<RECT>() as u32).is_err() && GetWindowRect(w, &mut q).is_err() {
            return false;
        }
        q.left < r && q.right > l && q.top < b && q.bottom > t
    }
}
fn is_shell_overlay(class: &str, exe: &str) -> bool {
    if matches!(class, "MultitaskingViewFrame" | "XamlExplorerHostIslandWindow" | "ForegroundStaging") {
        return true;
    }
    let name = file_stem(exe);
    name.eq_ignore_ascii_case("StartMenuExperienceHost")
        || name.eq_ignore_ascii_case("SearchHost")
        || name.eq_ignore_ascii_case("SearchApp")
        || name.eq_ignore_ascii_case("SearchUI")
        || name.eq_ignore_ascii_case("ShellExperienceHost")
}

/// Whether `h` belongs to a native Windows shell overlay (Start menu, Search, Task View, etc.).
pub fn shell_overlay(h: isize) -> bool {
    if h == 0 {
        return false;
    }
    unsafe {
        let w = hwnd(h);
        let mut p = 0;
        GetWindowThreadProcessId(w, Some(&mut p));
        if p == 0 || p == GetCurrentProcessId() {
            return false;
        }
        let c = class(w);
        if c == "ApplicationFrameWindow" {
            if let Ok(inner) = FindWindowExW(Some(w), None, w!("Windows.UI.Core.CoreWindow"), None) {
                GetWindowThreadProcessId(inner, Some(&mut p));
            }
        }
        let exe = process_path(p).unwrap_or_default();
        is_shell_overlay(&c, &exe)
    }
}

/// Windows itself says a full-screen game is running.
pub fn game_running() -> bool {
    unsafe { SHQueryUserNotificationState().is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN) }
}
/// Windows keeps a list of the games it has seen, for its Game Bar and Game Mode. It knows those that come from no shop
/// and those that fill the screen with an ordinary window. `exe` is a full path in small letters.
pub fn listed_game(exe: &str) -> bool {
    const LIST: &str = r"System\GameConfigStore\Children";
    /// A game started for the first time may join the list a moment later, so a no is asked about again.
    const AGAIN: Duration = Duration::from_secs(5);
    thread_local!(static LAST: RefCell<(String, bool, Option<Instant>)> = const { RefCell::new((String::new(), false, None)) });
    if exe.is_empty() {
        return false;
    }
    LAST.with_borrow_mut(|last| {
        if last.0 != exe || !last.1 && last.2.is_none_or(|t| t.elapsed() > AGAIN) {
            let yes = reg_keys(HKEY_CURRENT_USER, LIST).iter().any(|k| reg_text(HKEY_CURRENT_USER, &format!("{LIST}\\{k}"), "MatchedExeFullPath").is_some_and(|p| p.to_lowercase() == exe));
            *last = (exe.into(), yes, Some(Instant::now()));
        }
        last.1
    })
}

/// What Explorer puts its own surfaces in: the bubbles for volume and brightness, but also Alt+Tab and Task View.
const ISLAND: &str = "XamlExplorerHostIslandWindow";
/// Small enough for a bubble. The others cover the screen, or most of it.
fn bubble_size(r: RECT, screen: RECT) -> bool {
    let size = |r: RECT| (r.right - r.left, r.bottom - r.top);
    let ((w, h), (sw, sh)) = (size(r), size(screen));
    w > 0 && h > 0 && w * 3 < sw && h * 6 < sh
}
fn is_bubble(h: HWND) -> bool {
    unsafe {
        let mut r = RECT::default();
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetWindowRect(h, &mut r).is_ok() && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() && bubble_size(r, m.rcMonitor)
    }
}
/// Hide it, if it is still what it was. Explorer shows it again by itself the next time, whether we are there or not.
pub fn hide_bubble(h: isize) {
    let h = hwnd(h);
    unsafe {
        if IsWindowVisible(h).as_bool() && class(h) == ISLAND && is_bubble(h) {
            // Not waiting: if Explorer hangs, the bar must not hang with it.
            let _ = ShowWindowAsync(h, SW_HIDE);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// Something appeared, disappeared, moved between desktops, was dropped somewhere or minimised.
    List,
    /// Another process took the foreground.
    Foreground,
    /// The window in front moved or changed size; only with `FOLLOW`.
    Moved,
    /// A taskbar window of Explorer was shown.
    Taskbar,
    /// A window like the one Windows shows the volume in; which one.
    Bubble(isize),
}

/// Report `Change::Moved` as well.
pub static FOLLOW: AtomicBool = AtomicBool::new(false);
/// While a window is dragged it moves with every step of the mouse; this often is enough.
const MOVES: Duration = Duration::from_millis(50);

thread_local! {
    static POST: RefCell<Option<Post<Change>>> = const { RefCell::new(None) };
    static FOLLOWED: Cell<Option<HWINEVENTHOOK>> = const { Cell::new(None) };
    static MOVED: Cell<Option<Instant>> = const { Cell::new(None) };
    static SHOWN: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Watch for what the shell hook does not report. Runs on its own thread; costs nothing while nothing happens.
pub fn watch(post: Post<Change>) {
    unsafe extern "system" fn hook(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
        if obj != OBJID_WINDOW.0 || child != 0 || h.is_invalid() {
            return;
        }
        let what = match ev {
            EVENT_SYSTEM_FOREGROUND => {
                follow(h);
                Change::Foreground
            }
            // It may be on another screen now, which changes the list.
            EVENT_SYSTEM_MOVESIZEEND => Change::List,
            EVENT_OBJECT_LOCATIONCHANGE => {
                let now = Instant::now();
                if unsafe { GetAncestor(h, GA_ROOT) } != h || MOVED.get().is_some_and(|t| now - t < MOVES) {
                    return;
                }
                MOVED.set(Some(now));
                Change::Moved
            }
            EVENT_OBJECT_SHOW => {
                match class(h).as_str() {
                    "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" => {}
                    ISLAND if is_bubble(h) => return tell(Change::Bubble(id(h))),
                    _ => return,
                }
                // Explorer may show it as often as we hide it. Whoever hears of it looks again a little later.
                let now = Instant::now();
                if SHOWN.get().is_some_and(|t| now - t < MOVES) {
                    return;
                }
                SHOWN.set(Some(now));
                Change::Taskbar
            }
            _ => Change::List,
        };
        tell(what);
    }
    fn tell(what: Change) {
        POST.with_borrow(|p| {
            if let Some(p) = p {
                p(what)
            }
        });
    }
    /// Places are reported for everything that moves, the pointer included, so listen to one thread only.
    fn follow(h: HWND) {
        unsafe {
            if let Some(old) = FOLLOWED.take() {
                let _ = UnhookWinEvent(old);
            }
            if FOLLOW.load(Relaxed) {
                let thread = GetWindowThreadProcessId(h, None);
                if thread != 0 {
                    let e = EVENT_OBJECT_LOCATIONCHANGE;
                    FOLLOWED.set(Some(SetWinEventHook(e, e, None, Some(hook), 0, thread, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)));
                }
            }
        }
    }
    crate::util::thread("windows", move || unsafe {
        POST.set(Some(post));
        for (a, b) in [
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW),
        ] {
            SetWinEventHook(a, b, None, Some(hook), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        }
        follow(GetForegroundWindow());
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
    });
}

/// A readable name for a program without one: its file description, else the file name.
pub fn describe(exe: &str) -> String {
    use windows::Win32::Storage::FileSystem::*;
    let read = || unsafe {
        let p = HSTRING::from(exe);
        let n = GetFileVersionInfoSizeW(&p, None);
        if n == 0 {
            return None;
        }
        let mut b = vec![0u8; n as usize];
        GetFileVersionInfoW(&p, None, n, b.as_mut_ptr() as _).ok()?;
        let (mut q, mut len) = (std::ptr::null_mut(), 0u32);
        if !VerQueryValueW(b.as_ptr() as _, w!(r"\VarFileInfo\Translation"), &mut q, &mut len).as_bool() || len < 4 {
            return None;
        }
        let t = std::slice::from_raw_parts(q as *const u16, 2);
        let key = HSTRING::from(format!(r"\StringFileInfo\{:04x}{:04x}\FileDescription", t[0], t[1]));
        if !VerQueryValueW(b.as_ptr() as _, &key, &mut q, &mut len).as_bool() || len < 2 {
            return None;
        }
        let s = text(std::slice::from_raw_parts(q as *const u16, len as usize));
        (!s.trim().is_empty()).then(|| s.trim().to_string())
    };
    read().unwrap_or_else(|| file_stem(exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_shows_the_icon_it_was_given() {
        unsafe {
            let w = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("icon"), WS_POPUP, 0, 0, 10, 10, None, None, None, None).unwrap();
            assert!(icon(id(w)).is_none());
            let i = LoadIconW(None, IDI_WARNING).unwrap();
            SendMessageW(w, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(i.0 as isize)));
            assert!(icon(id(w)).is_some_and(|p| p.w > 0 && p.bgra.iter().any(|b| *b != 0)));
            DestroyWindow(w).unwrap();
            assert!(icon(id(w)).is_none(), "gone");
        }
    }
    #[test]
    fn a_program_windows_never_saw_as_a_game_is_not_listed() {
        assert!(!listed_game(""));
        assert!(!listed_game(r"c:\windows\explorer.exe"));
    }
    #[test]
    #[ignore = "needs a computer that has played something"]
    fn games_windows_has_seen_are_listed() {
        let list = r"System\GameConfigStore\Children";
        let all: Vec<_> = reg_keys(HKEY_CURRENT_USER, list).iter().filter_map(|k| reg_text(HKEY_CURRENT_USER, &format!("{list}\\{k}"), "MatchedExeFullPath")).collect();
        assert!(!all.is_empty());
        for p in all {
            assert!(listed_game(&p.to_lowercase()), "{p}");
        }
    }
    #[test]
    fn borderless_maximised_windows_are_not_full_screen() {
        let screen = RECT { left: 0, top: 0, right: 2560, bottom: 1600 };
        let over = RECT { left: -7, top: -7, right: 2567, bottom: 1607 };
        assert!(is_fullscreen_window("Chrome_WidgetWin_1", WS_POPUP, false, screen, screen));
        assert!(is_fullscreen_window("UnityWndClass", WINDOW_STYLE(0), false, screen, screen));
        assert!(is_fullscreen_window("Chrome_WidgetWin_1", WS_MAXIMIZE | WS_SYSMENU, true, screen, screen), "a video in a browser that was maximised");
        assert!(!is_fullscreen_window("Chrome_WidgetWin_1", WS_CAPTION | WS_THICKFRAME | WS_MAXIMIZE, true, over, screen));
        assert!(!is_fullscreen_window("Chrome_WidgetWin_1", WS_POPUP | WS_THICKFRAME | WS_MAXIMIZE, true, screen, screen));
        assert!(!is_fullscreen_window("Chrome_WidgetWin_1", WS_THICKFRAME, false, screen, screen));
        assert!(!is_fullscreen_window("IslandWindow", WS_POPUP, false, screen, screen));
        assert!(!is_fullscreen_window("Windows.UI.Core.CoreWindow", WS_POPUP, false, screen, screen));
    }
    #[test]
    fn a_bubble_is_small() {
        let screen = RECT { left: 1920, top: 0, right: 3840, bottom: 1080 };
        assert!(bubble_size(RECT { left: 2734, top: 960, right: 3026, bottom: 1037 }, screen));
        assert!(!bubble_size(screen, screen), "Task View");
        assert!(!bubble_size(RECT { left: 2200, top: 300, right: 3500, bottom: 700 }, screen), "Alt+Tab");
        assert!(!bubble_size(RECT::default(), screen));
    }
    #[test]
    fn click_through_and_overlay_styles() {
        assert!(click_through(WS_EX_TRANSPARENT | WS_EX_LAYERED));
        assert!(click_through(WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOPMOST));
        assert!(!click_through(WS_EX_TRANSPARENT));
        assert!(!click_through(WS_EX_LAYERED));
        assert!(!click_through(WINDOW_EX_STYLE(0)));
        assert!(overlay_style(WS_EX_TRANSPARENT | WS_EX_LAYERED));
        assert!(overlay_style(WS_EX_NOACTIVATE));
        assert!(!overlay_style(WS_EX_TOOLWINDOW));
        assert!(!overlay_style(WS_EX_TOPMOST));
    }
    #[test]
    fn shell_overlay_identifies_windows_start_and_excludes_desktop_and_apps() {
        assert!(is_shell_overlay("Windows.UI.Core.CoreWindow", r"C:\Windows\SystemApps\Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy\StartMenuExperienceHost.exe"));
        assert!(is_shell_overlay("Windows.UI.Core.CoreWindow", r"C:\Windows\SystemApps\MicrosoftWindows.Client.CBS_cw5n1h2txyewy\SearchHost.exe"));
        assert!(is_shell_overlay("Windows.UI.Core.CoreWindow", r"C:\Windows\SystemApps\ShellExperienceHost_cw5n1h2txyewy\ShellExperienceHost.exe"));
        assert!(is_shell_overlay("MultitaskingViewFrame", r"C:\Windows\explorer.exe"));
        assert!(is_shell_overlay("XamlExplorerHostIslandWindow", r"C:\Windows\explorer.exe"));
        assert!(!is_shell_overlay("Progman", r"C:\Windows\explorer.exe"));
        assert!(!is_shell_overlay("WorkerW", r"C:\Windows\explorer.exe"));
        assert!(!is_shell_overlay("CabinetWClass", r"C:\Windows\explorer.exe"));
        assert!(!is_shell_overlay("Chrome_WidgetWin_1", r"C:\Program Files\Google\Chrome\Application\chrome.exe"));
        assert!(!is_shell_overlay("GLFW30", r"C:\Program Files\Java\bin\javaw.exe"));
    }
    #[test]
    fn process_action_policy_denies_system_critical_elevated_and_identity_mismatch() {
        let normal = ProcessTarget { pid: 1234, create_time: 999 };
        assert_eq!(ProcessActionPolicy::evaluate(ProcessTarget { pid: 0, create_time: 999 }, true, false, "app.exe", false, false), Err(ProcessDeny::SystemPid));
        assert_eq!(ProcessActionPolicy::evaluate(ProcessTarget { pid: 4, create_time: 999 }, true, false, "app.exe", false, false), Err(ProcessDeny::SystemPid));
        assert_eq!(ProcessActionPolicy::evaluate(ProcessTarget { pid: 1234, create_time: 0 }, true, false, "app.exe", false, false), Err(ProcessDeny::IdentityMismatch));
        assert_eq!(ProcessActionPolicy::evaluate(normal, true, false, "app.exe", true, false), Err(ProcessDeny::ShellProcess));
        assert_eq!(ProcessActionPolicy::evaluate(normal, true, false, "app.exe", false, true), Err(ProcessDeny::CriticalExe));

        for critical in ["csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe", "smss.exe", "dwm.exe", "explorer.exe"] {
            let full = format!(r"C:\Windows\System32\{}", critical.to_uppercase());
            assert_eq!(ProcessActionPolicy::evaluate(normal, true, false, &full, false, false), Err(ProcessDeny::CriticalExe), "{critical}");
        }

        // Elevated target denied when GOAT is un-elevated, allowed when GOAT is elevated.
        assert_eq!(ProcessActionPolicy::evaluate(normal, false, true, r"C:\Program Files\App\app.exe", false, false), Err(ProcessDeny::ElevatedTarget));
        assert_eq!(ProcessActionPolicy::evaluate(normal, true, true, r"C:\Program Files\App\app.exe", false, false), Ok(()));
        assert_eq!(ProcessActionPolicy::evaluate(normal, false, false, r"C:\Program Files\App\app.exe", false, false), Ok(()));

        // PID reuse mismatch in end_verified must fail closed without touching the process.
        let pid = unsafe { GetCurrentProcessId() };
        let mut id = crate::util::process_identity(pid).unwrap();
        id.create_time ^= 1;
        assert!(!end_verified(id));
    }
    #[test]
    fn is_window_alive_and_polite_close_reject_invalid_and_shell_windows() {
        assert!(!is_window_alive(0));
        let shell = unsafe { id(GetShellWindow()) };
        if shell != 0 {
            assert!(!close(shell), "shell window must be denied by ProcessActionPolicy");
        }
        unsafe {
            let w = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("close test"), WS_POPUP, 0, 0, 10, 10, None, None, None, None).unwrap();
            assert!(is_window_alive(id(w)));
            assert!(close(id(w)));
            DestroyWindow(w).unwrap();
            assert!(!is_window_alive(id(w)));
            assert!(!close(id(w)));
        }
    }

    #[test]
    fn protected_detects_invalid_cloaked_and_display_affinity_windows() {
        assert!(protected(0), "invalid HWND must fail closed as protected");
        unsafe {
            let w = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("prot test"), WS_POPUP, 0, 0, 120, 80, None, None, None, None).unwrap();
            assert!(!protected(id(w)));
            assert!(SetWindowDisplayAffinity(w, WDA_EXCLUDEFROMCAPTURE).is_ok());
            assert!(protected(id(w)));
            assert!(SetWindowDisplayAffinity(w, WDA_NONE).is_ok());
            assert!(!protected(id(w)));

            let cloak: BOOL = true.into();
            let _ = DwmSetWindowAttribute(w, DWMWA_CLOAK, &cloak as *const _ as _, size_of::<BOOL>() as u32);
            if cloaked(w) {
                assert!(protected(id(w)));
            }
            DestroyWindow(w).unwrap();
            assert!(protected(id(w)));
        }
    }

    #[test]
    fn eligible_to_snap_rejects_invalid_shell_disabled_non_resizable_and_protected_windows() {
        assert!(!eligible_to_snap(0));
        let shell = unsafe { id(GetShellWindow()) };
        if shell != 0 {
            assert!(!eligible_to_snap(shell));
        }
        unsafe {
            let non_resizable = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("no thickframe"), WS_POPUP | WS_VISIBLE, 10, 10, 200, 120, None, None, None, None).unwrap();
            assert!(!eligible_to_snap(id(non_resizable)));
            DestroyWindow(non_resizable).unwrap();

            let disabled = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("disabled"), WS_OVERLAPPEDWINDOW | WS_DISABLED | WS_VISIBLE, 10, 10, 200, 120, None, None, None, None).unwrap();
            assert!(!eligible_to_snap(id(disabled)));
            DestroyWindow(disabled).unwrap();

            let tool = CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!("tool"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 10, 10, 200, 120, None, None, None, None).unwrap();
            assert!(!eligible_to_snap(id(tool)));
            DestroyWindow(tool).unwrap();

            let resizable = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("snap ok"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 20, 20, 320, 220, None, None, None, None).unwrap();
            assert!(eligible_to_snap(id(resizable)));
            assert!(SetWindowDisplayAffinity(resizable, WDA_EXCLUDEFROMCAPTURE).is_ok());
            assert!(!eligible_to_snap(id(resizable)));
            assert!(SetWindowDisplayAffinity(resizable, WDA_NONE).is_ok());

            let target = rect(40.0, 40.0, 400.0, 300.0);
            let snapped = snap_window(id(resizable), target);
            assert!(snapped.is_some());
            let (pre, applied) = snapped.unwrap();
            assert!(applied.w >= 1.0 && applied.h >= 1.0);
            assert!(restore_window_rect(id(resizable), pre));

            DestroyWindow(resizable).unwrap();
            assert!(!eligible_to_snap(id(resizable)));
            assert!(snap_window(id(resizable), target).is_none());
            assert!(!restore_window_rect(id(resizable), target));
        }
    }

    #[test]
    fn topmost_toggle_and_rejections_work_safely() {
        assert!(!is_topmost(0));
        assert!(!set_topmost(0, true));
        let shell = unsafe { id(GetShellWindow()) };
        if shell != 0 {
            assert!(!set_topmost(shell, true));
        }
        unsafe {
            let w = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("STATIC"), w!("topmost"), WS_POPUP | WS_VISIBLE, 0, 0, 100, 100, None, None, None, None).unwrap();
            assert!(!is_topmost(id(w)));
            assert!(set_topmost(id(w), true));
            assert!(is_topmost(id(w)));
            assert!(set_topmost(id(w), false));
            assert!(!is_topmost(id(w)));
            DestroyWindow(w).unwrap();
            assert!(!is_topmost(id(w)));
            assert!(!set_topmost(id(w), true));
        }
    }

    #[test]
    fn virtual_desktop_rejects_invalid_and_handles_live_windows_safely() {
        assert!(virtual_desktop(0).is_none());
        assert!(virtual_desktop_batch(&[]).is_empty());
        unsafe {
            let w = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("STATIC"), w!("vd test"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 10, 10, 120, 90, None, None, None, None).unwrap();
            let h = id(w);
            if let Some(info) = virtual_desktop(h) {
                assert_ne!(info.desktop_id, [0u8; 16]);
            }
            let batch = virtual_desktop_batch(&[0, h]);
            assert!(!batch.contains_key(&0));
            if let Some(info) = virtual_desktop(h) {
                assert_eq!(batch.get(&h), Some(&info.on_current));
            }
            DestroyWindow(w).unwrap();
            assert!(virtual_desktop(h).is_none());
            assert!(!virtual_desktop_batch(&[h]).contains_key(&h));
        }
    }

    #[test]
    fn move_to_rejects_invalid_and_shell_windows() {
        let landing = Landing {
            monitor: 0,
            seen: rect(40.0, 40.0, 300.0, 200.0),
            place: rect(40.0, 40.0, 300.0, 200.0),
            maximized: false,
        };
        assert!(!move_to(0, &landing));
        let shell = unsafe { id(GetShellWindow()) };
        if shell != 0 {
            assert!(!move_to(shell, &landing), "shell window must be denied by ProcessActionPolicy");
        }
        unsafe {
            let w = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("STATIC"), w!("move test"), WS_POPUP | WS_VISIBLE, 10, 10, 100, 100, None, None, None, None).unwrap();
            assert!(move_to(id(w), &landing));
            DestroyWindow(w).unwrap();
            assert!(!move_to(id(w), &landing));
        }
    }

    #[test]
    fn cross_thread_snap_window_settles_synchronously_for_undo_stack() {
        use goat_core::layout::SnapUndoStack;
        use std::sync::mpsc;

        let (tx, rx) = mpsc::channel::<isize>();
        let worker = std::thread::spawn(move || unsafe {
            let w = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("cross-thread snap"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                40,
                40,
                320,
                220,
                None,
                None,
                None,
                None,
            )
            .expect("create cross-thread test window");
            let _ = tx.send(id(w));
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_APP {
                    let _ = DestroyWindow(w);
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });

        let h = rx.recv().expect("receive cross-thread HWND");
        let pid = unsafe { GetCurrentProcessId() };
        let create_time = crate::util::process_identity(pid).expect("current process identity").create_time;
        let target = rect(80.0, 80.0, 420.0, 320.0);

        let (pre, applied) = snap_window(h, target).expect("snap_window on cross-thread window");
        let settled = window_seen_rect(h).expect("settled seen rect");
        assert!((applied.x - settled.x).abs() < 0.5 && (applied.y - settled.y).abs() < 0.5 && (applied.w - settled.w).abs() < 0.5 && (applied.h - settled.h).abs() < 0.5);

        let mut undo = SnapUndoStack::default();
        undo.push(h, pid, create_time, pre, applied);
        assert_eq!(undo.pop_undo_if_unmodified_for(h, pid, create_time, settled), Some(pre));
        assert!(restore_window_rect(h, pre));

        unsafe {
            let _ = PostMessageW(Some(hwnd(h)), WM_APP, WPARAM(0), LPARAM(0));
        }
        worker.join().expect("join cross-thread window worker");
        assert!(!is_window_alive(h));
    }

    #[test]
    fn show_desktop_restore_rejects_mismatched_identity_and_corner_suppression_is_safe() {
        assert_eq!(restore_show_desktop_targets(&[ShowDesktopEntry { hwnd: 0, pid: 1, create_time: 1 }]), 0);
        unsafe {
            let w = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("sd test"), WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, None, None, None, None).unwrap();
            let _ = ShowWindow(w, SW_MINIMIZE);
            let bad = ShowDesktopEntry { hwnd: id(w), pid: GetCurrentProcessId(), create_time: 1 };
            assert_eq!(restore_show_desktop_targets(&[bad]), 0, "mismatched create_time must not restore");
            DestroyWindow(w).unwrap();
        }
        let supp = corner_suppression(0);
        assert!(!supp.fullscreen);
    }
}
