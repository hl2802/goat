//! Processor, memory, disks, network traffic. Read only while something shows them.
use crate::Post;
use goat_core::hubs::{DiskSnapshot, MetricsSnapshot, ProcessMetricSnapshot, SubscriberHub};
use std::collections::HashMap;
use std::sync::mpsc::{sync_channel, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::DeviceIoControl;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Disk {
    pub letter: char,
    pub label: String,
    pub free: u64,
    pub total: u64,
    /// How much of the time the drive it is on was at work, 0–1.
    pub busy: f32,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Stats {
    /// 0–1.
    pub cpu: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub disks: Vec<Disk>,
    /// Bytes per second.
    pub down: f64,
    pub up: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Process {
    pub exe: String,
    pub cpu: f32,
    pub memory: u64,
}

#[derive(Default)]
pub struct Sampler {
    cpu: (u64, u64),
    net: Option<(u64, u64, Instant)>,
    /// Idle time and clock of each drive, by its number.
    drives: HashMap<u32, (i64, i64)>,
    /// `(creation_time, kernel + user)` per PID for `top()`.
    per_process: HashMap<u32, (u64, u64)>,
    process_total: u64,
    top_at: Option<Instant>,
}

fn ft(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}
fn cpu_times() -> (u64, u64) {
    let (mut i, mut k, mut u) = Default::default();
    unsafe {
        let _ = GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u));
    }
    // Kernel time includes idle time.
    (ft(i), ft(k) + ft(u))
}

impl Sampler {
    pub fn sample(&mut self, disks: bool, disk_activity: bool) -> Stats {
        let (idle, total) = cpu_times();
        let (di, dt) = (idle.saturating_sub(self.cpu.0), total.saturating_sub(self.cpu.1));
        let first = self.cpu.1 == 0;
        self.cpu = (idle, total);
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        unsafe {
            let _ = GlobalMemoryStatusEx(&mut m);
        }
        let (rx, tx) = traffic();
        let now = Instant::now();
        let (mut down, mut up) = (0.0, 0.0);
        if let Some((r0, t0, at)) = self.net {
            let s = (now - at).as_secs_f64().max(0.001);
            (down, up) = (rx.saturating_sub(r0) as f64 / s, tx.saturating_sub(t0) as f64 / s);
        }
        self.net = Some((rx, tx, now));
        let mut list = if disks { self::disks() } else { vec![] };
        if disk_activity && !list.is_empty() {
            self.activity(&mut list);
        } else {
            self.drives.clear();
        }
        Stats { cpu: if first || dt == 0 { 0.0 } else { 1.0 - di as f32 / dt as f32 }, mem_used: m.ullTotalPhys - m.ullAvailPhys, mem_total: m.ullTotalPhys, disks: list, down, up }
    }

    /// Partitions of one drive share its activity, as in Task Manager.
    fn activity(&mut self, disks: &mut [Disk]) {
        let mut seen = std::collections::HashMap::new();
        for d in disks {
            let Some(n) = drive(d.letter) else { continue };
            let Some(now) = seen.get(&n).copied().or_else(|| drive_times(n)) else { continue };
            seen.insert(n, now);
            d.busy = self.drives.get(&n).map_or(0.0, |was| busy(*was, now));
        }
        self.drives = seen;
    }

    /// Drop cached per-process timings so reopening the widget starts fresh.
    pub fn clear_top(&mut self) {
        self.per_process.clear();
        self.process_total = 0;
        self.top_at = None;
    }

    /// The hungriest programs, processes of one program added together.
    pub fn top(&mut self, n: usize, by_memory: bool) -> Vec<Process> {
        let now = Instant::now();
        // When the widget was closed (e.g. with no stats island on the bar), old deltas are stale.
        if self.top_at.is_some_and(|t| now.saturating_duration_since(t) > Duration::from_secs(5)) {
            self.clear_top();
        }
        let mut by_exe: HashMap<String, (f32, u64)> = HashMap::new();
        let mut seen = HashMap::with_capacity(self.per_process.len());
        let (_, total) = cpu_times();
        let dt = total.saturating_sub(self.process_total).max(1);
        let mut buf = [0u16; 1024];
        unsafe {
            let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return vec![] };
            let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(s, &mut e).is_ok();
            while more {
                let pid = e.th32ProcessID;
                if let Some(p) = (pid > 4).then(|| OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()).flatten() {
                    let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
                    let _ = GetProcessMemoryInfo(p, &mut c as *mut _ as _, size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32);
                    let (mut a, mut b, mut k, mut u) = Default::default();
                    let _ = GetProcessTimes(p, &mut a, &mut b, &mut k, &mut u);
                    let mut len = buf.len() as u32;
                    let exe = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).map(|_| String::from_utf16_lossy(&buf[..len as usize])).unwrap_or_default();
                    let _ = CloseHandle(p);
                    let (created, used) = (ft(a), ft(k) + ft(u));
                    let cpu = process_cpu(self.per_process.get(&pid).copied(), created, used, dt);
                    seen.insert(pid, (created, used));
                    if !exe.is_empty() {
                        let entry = by_exe.entry(exe).or_insert((0.0, 0));
                        entry.0 += cpu;
                        entry.1 += c.PrivateUsage as u64;
                    }
                }
                more = Process32NextW(s, &mut e).is_ok();
            }
            let _ = CloseHandle(s);
        }
        self.per_process = seen;
        self.process_total = total;
        self.top_at = Some(now);
        let mut out: Vec<Process> = by_exe.into_iter().map(|(exe, (cpu, memory))| Process { exe, cpu, memory }).collect();
        if by_memory {
            out.sort_by_key(|p| std::cmp::Reverse(p.memory));
        } else {
            out.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.memory.cmp(&a.memory)));
        }
        out.truncate(n);
        out
    }
}

fn process_cpu(old: Option<(u64, u64)>, created: u64, used: u64, dt: u64) -> f32 {
    match old {
        // Ignore a reused PID so a new process does not inherit an old one's CPU delta.
        Some((old_created, old_used)) if old_created == created && dt > 0 => used.saturating_sub(old_used) as f32 / dt as f32,
        _ => 0.0,
    }
}

fn traffic() -> (u64, u64) {
    unsafe {
        // Only the interface that leads to the internet; virtual ones would count twice.
        let mut i = 0u32;
        if GetBestInterface(u32::from_le_bytes([1, 1, 1, 1]), &mut i) != 0 {
            return (0, 0);
        }
        let mut row = MIB_IF_ROW2 { InterfaceIndex: i, ..Default::default() };
        if GetIfEntry2(&mut row).is_err() {
            return (0, 0);
        }
        (row.InOctets, row.OutOctets)
    }
}

/// The part of the time between two readings of (idle time, clock) that was not idle.
fn busy(was: (i64, i64), now: (i64, i64)) -> f32 {
    let (idle, time) = (now.0 - was.0, now.1 - was.1);
    if time <= 0 {
        return 0.0;
    }
    (1.0 - idle as f64 / time as f64).clamp(0.0, 1.0) as f32
}
/// Ask a drive something that needs no rights and does not wake it up.
fn ask<T: Default>(path: &str, code: u32) -> Option<T> {
    unsafe {
        let h = CreateFileW(&HSTRING::from(path), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None).ok()?;
        let (mut out, mut n) = (T::default(), 0u32);
        let done = DeviceIoControl(h, code, None, 0, Some(&mut out as *mut T as _), size_of::<T>() as u32, Some(&mut n), None);
        let _ = CloseHandle(h);
        done.ok().map(|_| out)
    }
}
/// The number of the drive a letter is on. A volume over several drives has none.
fn drive(letter: char) -> Option<u32> {
    ask::<STORAGE_DEVICE_NUMBER>(&format!(r"\\.\{letter}:"), IOCTL_STORAGE_GET_DEVICE_NUMBER).map(|d| d.DeviceNumber)
}
fn drive_times(n: u32) -> Option<(i64, i64)> {
    ask::<DISK_PERFORMANCE>(&format!(r"\\.\PhysicalDrive{n}"), IOCTL_DISK_PERFORMANCE).map(|p| (p.IdleTime, p.QueryTime))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatsAsk {
    pub disks: bool,
    pub disk_activity: bool,
    pub top: Option<bool>,
}

enum StatsHubMsg {
    Ask(StatsAsk),
    Wake,
    Stop,
}

/// Handle to the hub-backed system metrics worker with bounded queue and join deadline.
pub struct StatsHubHandle {
    tx: SyncSender<StatsHubMsg>,
    done: Arc<(Mutex<bool>, Condvar)>,
    thread: Option<JoinHandle<()>>,
    hub: SubscriberHub<MetricsSnapshot>,
    activity_id: Option<u64>,
}

impl StatsHubHandle {
    pub fn request(&self, ask: StatsAsk) -> bool {
        match self.tx.try_send(StatsHubMsg::Ask(ask)) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => false,
        }
    }

    pub fn is_finished(&self) -> bool {
        *self.done.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Signals shutdown and waits up to `deadline` for the sampler thread to exit.
    pub fn shutdown(mut self, deadline: Duration) -> bool {
        if let Some(id) = self.activity_id.take() {
            self.hub.remove_activity_listener(id);
        }
        self.hub.cancel();
        let _ = self.tx.try_send(StatsHubMsg::Stop);
        let (lock, cvar) = &*self.done;
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let (guard, _) = cvar.wait_timeout_while(guard, deadline, |finished| !*finished).unwrap_or_else(|e| e.into_inner());
        let finished = *guard;
        drop(guard);
        if finished {
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
        }
        finished
    }
}

impl Drop for StatsHubHandle {
    fn drop(&mut self) {
        if let Some(id) = self.activity_id.take() {
            self.hub.remove_activity_listener(id);
        }
        let _ = self.tx.try_send(StatsHubMsg::Stop);
    }
}

fn to_metrics_snapshot(stats: &Stats, top: Option<&[Process]>) -> MetricsSnapshot {
    MetricsSnapshot {
        cpu_pct: (stats.cpu * 100.0).clamp(0.0, 100.0),
        ram_used_bytes: stats.mem_used,
        ram_total_bytes: stats.mem_total,
        gpu_pct: None,
        gpu_temp_c: None,
        npu_pct: None,
        disk_bps: 0,
        net_rx_bps: stats.down,
        net_tx_bps: stats.up,
        disks: stats
            .disks
            .iter()
            .map(|d| DiskSnapshot {
                letter: d.letter,
                label: d.label.clone(),
                free_bytes: d.free,
                total_bytes: d.total,
                busy_pct: (d.busy * 100.0).clamp(0.0, 100.0),
            })
            .collect(),
        top_processes: top
            .unwrap_or(&[])
            .iter()
            .map(|p| ProcessMetricSnapshot {
                pid: 0,
                create_time: 0,
                key: p.exe.clone(),
                display: crate::util::file_stem(&p.exe),
                exe_path: Some(p.exe.clone()),
                cpu_pct: (p.cpu * 100.0).clamp(0.0, 100.0),
                memory_bytes: p.memory,
                protected: false,
                admin: false,
            })
            .collect(),
    }
    .bounded()
}

/// Starts a shared metrics sampler that publishes into `hub` (and optionally `post`),
/// suspending all system/disk/process polling whenever `hub.subscriber_count() == 0`.
pub fn start_with_hub(
    hub: SubscriberHub<MetricsSnapshot>,
    interval: Duration,
    post: Option<Post<(Stats, Option<Vec<Process>>)>>,
) -> StatsHubHandle {
    let (tx, rx) = sync_channel::<StatsHubMsg>(16);
    let wake_tx = tx.clone();
    let activity_id = hub.on_activity(Arc::new(move |_| {
        let _ = wake_tx.try_send(StatsHubMsg::Wake);
    }));
    let done = Arc::new((Mutex::new(false), Condvar::new()));
    let done_worker = Arc::clone(&done);
    let hub_worker = hub.clone();
    let poll_every = interval.max(Duration::from_millis(100));

    let thread = std::thread::Builder::new()
        .name("stats-hub".into())
        .stack_size(512 * 1024)
        .spawn(move || {
            struct DoneGuard(Arc<(Mutex<bool>, Condvar)>);
            impl Drop for DoneGuard {
                fn drop(&mut self) {
                    let (lock, cvar) = &*self.0;
                    *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
                    cvar.notify_all();
                }
            }
            let _done_guard = DoneGuard(done_worker);
            let mut sampler = Sampler::default();
            let mut ask = StatsAsk::default();
            loop {
                if hub_worker.is_cancelled() {
                    break;
                }
                if !hub_worker.is_active() {
                    sampler.clear_top();
                    sampler.drives.clear();
                    sampler.net = None;
                    sampler.cpu = (0, 0);
                    match rx.recv() {
                        Ok(StatsHubMsg::Ask(a)) => ask = a,
                        Ok(StatsHubMsg::Wake) => {}
                        Ok(StatsHubMsg::Stop) | Err(_) => break,
                    }
                    continue;
                }
                let sample_now = sampler.sample(ask.disks, ask.disk_activity);
                let top = match ask.top {
                    Some(by_mem) => Some(sampler.top(6, by_mem)),
                    None => {
                        sampler.clear_top();
                        None
                    }
                };
                hub_worker.publish(to_metrics_snapshot(&sample_now, top.as_deref()));
                if let Some(p) = &post {
                    p((sample_now, top));
                }
                match rx.recv_timeout(poll_every) {
                    Ok(StatsHubMsg::Ask(a)) => ask = a,
                    Ok(StatsHubMsg::Wake) => {}
                    Ok(StatsHubMsg::Stop) => break,
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                while let Ok(extra) = rx.try_recv() {
                    match extra {
                        StatsHubMsg::Ask(a) => ask = a,
                        StatsHubMsg::Wake => {}
                        StatsHubMsg::Stop => return,
                    }
                }
            }
        })
        .ok();

    if thread.is_none() {
        let (lock, cvar) = &*done;
        *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
        cvar.notify_all();
    }

    StatsHubHandle { tx, done, thread, hub, activity_id }
}

/// The letters of the disks that are built in, or behave like it.
pub(crate) fn fixed() -> Vec<char> {
    const FIXED: u32 = 3;
    let mask = unsafe { GetLogicalDrives() };
    let letters = (0..26u32).filter(|i| mask & (1 << i) != 0).map(|i| (b'A' + i as u8) as char);
    letters.filter(|l| unsafe { GetDriveTypeW(&HSTRING::from(format!("{l}:\\"))) == FIXED }).collect()
}
pub fn disks() -> Vec<Disk> {
    fixed()
        .into_iter()
        .filter_map(|letter| unsafe {
            let root = HSTRING::from(format!("{letter}:\\"));
            let (mut free, mut total) = (0u64, 0u64);
            GetDiskFreeSpaceExW(&root, Some(&mut free), Some(&mut total), None).ok()?;
            let mut b = [0u16; 64];
            let _ = GetVolumeInformationW(&root, Some(&mut b), None, None, None, None);
            (total > 0).then(|| Disk { letter, label: crate::util::text(&b), free, total, busy: 0.0 })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn activity_is_the_time_not_idle() {
        assert_eq!(busy((0, 0), (75, 100)), 0.25);
        assert_eq!(busy((50, 100), (50, 200)), 1.0);
        // The two clocks are not read at the very same moment.
        assert_eq!(busy((0, 0), (101, 100)), 0.0);
        assert_eq!(busy((10, 100), (10, 100)), 0.0);
        // After a drive was taken out and another has its number.
        assert_eq!(busy((500, 900), (1, 2)), 0.0);
    }
    #[test]
    fn process_cpu_ignores_reused_pids_and_clears_state() {
        assert_eq!(process_cpu(None, 10, 50, 100), 0.0);
        assert_eq!(process_cpu(Some((10, 20)), 10, 45, 100), 0.25);
        assert_eq!(process_cpu(Some((10, 20)), 99, 45, 100), 0.0);
        let mut s = Sampler { process_total: 123, top_at: Some(Instant::now()), ..Default::default() };
        s.per_process.insert(42, (10, 20));
        s.clear_top();
        assert!(s.per_process.is_empty());
        assert_eq!(s.process_total, 0);
        assert!(s.top_at.is_none());
    }
    #[test]
    fn sample_skips_disks_and_clears_drive_history_when_unused() {
        let mut s = Sampler::default();
        s.drives.insert(0, (10, 20));
        let out = s.sample(false, false);
        assert!(out.disks.is_empty());
        assert!(s.drives.is_empty());
    }

    #[test]
    fn hub_suspends_when_no_subscribers_and_shuts_down_within_deadline() {
        let hub = SubscriberHub::<MetricsSnapshot>::new();
        let handle = start_with_hub(hub.clone(), Duration::from_millis(50), None);
        // No subscribers -> stays inactive with zero revisions published.
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(hub.revision(), 0);

        let guard = hub.subscribe();
        assert!(hub.wait_for_change(0, Duration::from_secs(2)));
        let rev_after = hub.revision();
        assert!(rev_after >= 1);

        drop(guard);
        assert!(!hub.is_active());
        assert!(handle.shutdown(Duration::from_secs(2)));
        assert!(hub.is_cancelled());
    }
}
