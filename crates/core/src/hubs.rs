//! Cross-ABI pure-Rust subscriber hubs and domain snapshots shared between
//! `goat-platform`, `goat-shell`, and `goat-island`.
//!
//! All types here are free of Win32 / WinRT ABI handles so crates compiled
//! against different `windows` versions can bridge through pure-Rust snapshots
//! and trait objects without duplicate background listeners or polling.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// Default bounded snapshot history retained per hub.
pub const DEFAULT_HISTORY_CAPACITY: usize = 16;
/// Maximum number of registered update or activity hooks per hub.
pub const MAX_HUB_LISTENERS: usize = 64;
/// Maximum number of notification summaries kept in a `NotifySnapshot`.
pub const MAX_NOTIFY_ITEMS: usize = 64;
pub const MAX_NOTIFY_APP_CHARS: usize = 128;
pub const MAX_NOTIFY_TITLE_CHARS: usize = 200;
pub const MAX_NOTIFY_BODY_CHARS: usize = 400;
/// Maximum number of audio devices / app sessions kept in an `AudioSnapshot`.
pub const MAX_AUDIO_DEVICES: usize = 32;
pub const MAX_AUDIO_SESSIONS: usize = 128;
/// Maximum number of Wi-Fi / Bluetooth entries kept in a `PowerNetSnapshot`.
pub const MAX_WIFI_NETWORKS: usize = 64;
pub const MAX_BLUETOOTH_DEVICES: usize = 64;
/// Maximum number of disks / top processes kept in a `MetricsSnapshot`.
pub const MAX_METRIC_DISKS: usize = 26;
pub const MAX_METRIC_PROCESSES: usize = 64;

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    s.chars().take(max_chars).collect()
}

pub type UpdateHook<T> = Arc<dyn Fn(&T, u64) + Send + Sync>;
pub type ActivityHook = Arc<dyn Fn(bool) + Send + Sync>;

struct HubState<T> {
    snapshot: Option<T>,
    revision: u64,
    subscribers: usize,
    cancelled: bool,
    next_listener_id: u64,
    max_history: usize,
    history: VecDeque<(u64, T)>,
    update_hooks: Vec<(u64, UpdateHook<T>)>,
    activity_hooks: Vec<(u64, ActivityHook)>,
}

struct HubInner<T> {
    state: Mutex<HubState<T>>,
    wake: Condvar,
}

/// Pure-Rust thread-safe snapshot & subscriber hub with monotonic revisions,
/// bounded update history, RAII subscriber counting, cancellation, and
/// lock-free listener invocation.
pub struct SubscriberHub<T: Clone + Send + Sync> {
    inner: Arc<HubInner<T>>,
}

impl<T: Clone + Send + Sync> Clone for SubscriberHub<T> {
    fn clone(&self) -> Self {
        Self { inner: Arc::clone(&self.inner) }
    }
}

impl<T: Clone + Send + Sync> Default for SubscriberHub<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Clone + Send + Sync> SubscriberHub<T> {
    pub fn new() -> Self {
        Self::with_max_history(DEFAULT_HISTORY_CAPACITY)
    }

    pub fn with_max_history(max_history: usize) -> Self {
        Self {
            inner: Arc::new(HubInner {
                state: Mutex::new(HubState {
                    snapshot: None,
                    revision: 0,
                    subscribers: 0,
                    cancelled: false,
                    next_listener_id: 1,
                    max_history: max_history.max(1),
                    history: VecDeque::new(),
                    update_hooks: Vec::new(),
                    activity_hooks: Vec::new(),
                }),
                wake: Condvar::new(),
            }),
        }
    }

    pub fn shared() -> Arc<Self> {
        Arc::new(Self::new())
    }

    /// Acquires an RAII subscription guard. When `subscriber_count` transitions
    /// `0 -> 1` (and the hub is not cancelled), activity hooks and waiters are
    /// notified outside the mutex.
    pub fn subscribe(&self) -> HubGuard<T> {
        let (became_active, hooks) = {
            let mut s = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            let prev = s.subscribers;
            s.subscribers = s.subscribers.saturating_add(1);
            let became_active = prev == 0 && !s.cancelled;
            let hooks = if became_active {
                self.inner.wake.notify_all();
                s.activity_hooks.iter().map(|(_, h)| Arc::clone(h)).collect()
            } else {
                Vec::new()
            };
            (became_active, hooks)
        };
        if became_active {
            for hook in hooks {
                hook(true);
            }
        }
        HubGuard { inner: Arc::clone(&self.inner) }
    }

    pub fn subscriber_count(&self) -> usize {
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner()).subscribers
    }

    /// True while at least one subscriber is attached and the hub has not been cancelled.
    pub fn is_active(&self) -> bool {
        let s = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        s.subscribers > 0 && !s.cancelled
    }

    pub fn revision(&self) -> u64 {
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner()).revision
    }

    pub fn is_cancelled(&self) -> bool {
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner()).cancelled
    }

    /// Permanently marks this hub cancelled, waking any waiting producers and
    /// notifying activity hooks (`false`) outside the mutex if previously active.
    pub fn cancel(&self) {
        let hooks = {
            let mut s = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            if s.cancelled {
                return;
            }
            let was_active = s.subscribers > 0;
            s.cancelled = true;
            self.inner.wake.notify_all();
            if was_active {
                s.activity_hooks.iter().map(|(_, h)| Arc::clone(h)).collect()
            } else {
                Vec::new()
            }
        };
        for hook in hooks {
            hook(false);
        }
    }

    pub fn snapshot(&self) -> Option<T> {
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner()).snapshot.clone()
    }

    pub fn snapshot_with_revision(&self) -> (u64, Option<T>) {
        let s = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        (s.revision, s.snapshot.clone())
    }

    /// Returns bounded recent updates whose revision is strictly greater than `since_revision`.
    pub fn recent_updates(&self, since_revision: u64) -> Vec<(u64, T)> {
        let s = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        s.history.iter().filter(|(rev, _)| *rev > since_revision).cloned().collect()
    }

    /// Publishes a new snapshot, advancing `revision` monotonically and invoking
    /// `on_update` hooks outside the mutex. Ignored if cancelled.
    pub fn publish(&self, value: T) -> u64 {
        let (rev, snapshot, hooks) = {
            let mut s = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            if s.cancelled {
                return s.revision;
            }
            s.revision = s.revision.saturating_add(1);
            let rev = s.revision;
            if s.history.len() >= s.max_history {
                s.history.pop_front();
            }
            s.history.push_back((rev, value.clone()));
            s.snapshot = Some(value.clone());
            self.inner.wake.notify_all();
            let hooks: Vec<UpdateHook<T>> = s.update_hooks.iter().map(|(_, h)| Arc::clone(h)).collect();
            (rev, value, hooks)
        };
        for hook in hooks {
            hook(&snapshot, rev);
        }
        rev
    }

    /// Publishes `value` only when it differs from the current snapshot.
    pub fn publish_if_changed(&self, value: T) -> Option<u64>
    where
        T: PartialEq,
    {
        let (rev, snapshot, hooks) = {
            let mut s = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            if s.cancelled || s.snapshot.as_ref() == Some(&value) {
                return None;
            }
            s.revision = s.revision.saturating_add(1);
            let rev = s.revision;
            if s.history.len() >= s.max_history {
                s.history.pop_front();
            }
            s.history.push_back((rev, value.clone()));
            s.snapshot = Some(value.clone());
            self.inner.wake.notify_all();
            let hooks: Vec<UpdateHook<T>> = s.update_hooks.iter().map(|(_, h)| Arc::clone(h)).collect();
            (rev, value, hooks)
        };
        for hook in hooks {
            hook(&snapshot, rev);
        }
        Some(rev)
    }

    /// Mutates the current snapshot in place; publishes and notifies if `f` returns `true`.
    pub fn update(&self, f: impl FnOnce(&mut Option<T>) -> bool) -> u64 {
        let (rev, updated, hooks) = {
            let mut s = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            if s.cancelled {
                return s.revision;
            }
            let mut candidate = s.snapshot.clone();
            if !f(&mut candidate) {
                return s.revision;
            }
            let Some(value) = candidate else {
                s.snapshot = None;
                return s.revision;
            };
            s.revision = s.revision.saturating_add(1);
            let rev = s.revision;
            if s.history.len() >= s.max_history {
                s.history.pop_front();
            }
            s.history.push_back((rev, value.clone()));
            s.snapshot = Some(value.clone());
            self.inner.wake.notify_all();
            let hooks: Vec<UpdateHook<T>> = s.update_hooks.iter().map(|(_, h)| Arc::clone(h)).collect();
            (rev, Some(value), hooks)
        };
        if let Some(snapshot) = updated {
            for hook in hooks {
                hook(&snapshot, rev);
            }
        }
        rev
    }

    /// Registers an update listener invoked outside the hub mutex. Returns `None`
    /// if cancelled or if `MAX_HUB_LISTENERS` is reached.
    pub fn on_update(&self, hook: UpdateHook<T>) -> Option<u64> {
        let mut s = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.cancelled || s.update_hooks.len() >= MAX_HUB_LISTENERS {
            return None;
        }
        let id = s.next_listener_id;
        s.next_listener_id = s.next_listener_id.saturating_add(1);
        s.update_hooks.push((id, hook));
        Some(id)
    }

    pub fn remove_listener(&self, id: u64) -> bool {
        let mut s = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let before = s.update_hooks.len();
        s.update_hooks.retain(|(hid, _)| *hid != id);
        s.update_hooks.len() != before
    }

    /// Registers an activity listener notified when `is_active()` transitions
    /// between `false` and `true` (outside the mutex).
    pub fn on_activity(&self, hook: ActivityHook) -> Option<u64> {
        let mut s = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.cancelled || s.activity_hooks.len() >= MAX_HUB_LISTENERS {
            return None;
        }
        let id = s.next_listener_id;
        s.next_listener_id = s.next_listener_id.saturating_add(1);
        s.activity_hooks.push((id, hook));
        Some(id)
    }

    pub fn remove_activity_listener(&self, id: u64) -> bool {
        let mut s = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let before = s.activity_hooks.len();
        s.activity_hooks.retain(|(hid, _)| *hid != id);
        s.activity_hooks.len() != before
    }

    /// Blocks while `subscriber_count == 0` and not cancelled, up to `timeout`.
    /// Returns `true` if active on return, `false` if cancelled or timed out inactive.
    pub fn wait_while_inactive(&self, timeout: Duration) -> bool {
        let guard = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let (guard, _) = self
            .inner
            .wake
            .wait_timeout_while(guard, timeout, |s| s.subscribers == 0 && !s.cancelled)
            .unwrap_or_else(|e| e.into_inner());
        guard.subscribers > 0 && !guard.cancelled
    }

    /// Blocks until `revision != since_revision` or `cancelled`, up to `timeout`.
    pub fn wait_for_change(&self, since_revision: u64, timeout: Duration) -> bool {
        let guard = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let (guard, _) = self
            .inner
            .wake
            .wait_timeout_while(guard, timeout, |s| s.revision == since_revision && !s.cancelled)
            .unwrap_or_else(|e| e.into_inner());
        guard.revision != since_revision && !guard.cancelled
    }
}

/// RAII subscription token; dropping it decrements `subscriber_count` and
/// notifies activity listeners when the last subscriber leaves (`1 -> 0`).
pub struct HubGuard<T: Clone + Send + Sync> {
    inner: Arc<HubInner<T>>,
}

impl<T: Clone + Send + Sync> Drop for HubGuard<T> {
    fn drop(&mut self) {
        let (became_inactive, hooks) = {
            let mut s = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            s.subscribers = s.subscribers.saturating_sub(1);
            let became_inactive = s.subscribers == 0 && !s.cancelled;
            let hooks = if became_inactive {
                self.inner.wake.notify_all();
                s.activity_hooks.iter().map(|(_, h)| Arc::clone(h)).collect()
            } else {
                Vec::new()
            };
            (became_inactive, hooks)
        };
        if became_inactive {
            for hook in hooks {
                hook(false);
            }
        }
    }
}

/// Pure-Rust snapshot of the active media session (GSMTC + volume).
#[derive(Clone, Debug, PartialEq)]
pub struct MediaSnapshot {
    pub app_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    pub can_seek: bool,
    pub can_next: bool,
    pub can_prev: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub updated_at_ms: u64,
    pub rate: f64,
    pub volume: f32,
    pub muted: bool,
    pub sources: usize,
    pub player_index: usize,
    pub art: Option<Arc<Vec<u8>>>,
}

impl Default for MediaSnapshot {
    fn default() -> Self {
        Self {
            app_id: String::new(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            playing: false,
            can_seek: false,
            can_next: false,
            can_prev: false,
            position_ms: 0,
            duration_ms: 0,
            updated_at_ms: 0,
            rate: 1.0,
            volume: 1.0,
            muted: false,
            sources: 0,
            player_index: 0,
            art: None,
        }
    }
}

/// Pure-Rust snapshot of an audio output endpoint.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub headphones: bool,
}

/// Pure-Rust snapshot of an app audio session (volume, mute, peak).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppAudioSnapshot {
    pub exe: String,
    pub name: String,
    pub volume: f32,
    pub muted: bool,
    pub playing: bool,
    pub peak: f32,
    pub pids: Vec<u32>,
}

/// Pure-Rust snapshot of master/mic audio, outputs, per-app sessions, and spectrum bands.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioSnapshot {
    pub master_volume: f32,
    pub master_muted: bool,
    pub mic_volume: f32,
    pub mic_muted: bool,
    pub active_device: String,
    pub devices: Vec<AudioDeviceInfo>,
    pub app_sessions: Vec<AppAudioSnapshot>,
    pub bands: [f32; 5],
}

impl AudioSnapshot {
    pub fn bounded(mut self) -> Self {
        self.devices.truncate(MAX_AUDIO_DEVICES);
        self.app_sessions.truncate(MAX_AUDIO_SESSIONS);
        self
    }
}

/// Bounded & optionally redacted notification summary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotifySummary {
    pub id: u32,
    pub app: String,
    pub aumid: String,
    pub title: String,
    pub body: String,
    pub at_unix_ms: i64,
    pub redacted: bool,
}

impl NotifySummary {
    pub fn bounded(
        id: u32,
        app: &str,
        aumid: &str,
        title: &str,
        body: &str,
        at_unix_ms: i64,
        redact_body: bool,
    ) -> Self {
        Self {
            id,
            app: truncate_chars(app, MAX_NOTIFY_APP_CHARS),
            aumid: truncate_chars(aumid, MAX_NOTIFY_APP_CHARS),
            title: truncate_chars(title, MAX_NOTIFY_TITLE_CHARS),
            body: if redact_body { String::new() } else { truncate_chars(body, MAX_NOTIFY_BODY_CHARS) },
            at_unix_ms,
            redacted: redact_body,
        }
    }
}

/// Pure-Rust snapshot of active Windows toast notifications.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotifySnapshot {
    pub access_granted: Option<bool>,
    pub unread_count: usize,
    pub dnd: bool,
    pub items: Vec<NotifySummary>,
    pub new_ids: Vec<u32>,
}

impl NotifySnapshot {
    pub fn bounded(mut self) -> Self {
        self.items.truncate(MAX_NOTIFY_ITEMS);
        self.new_ids.truncate(MAX_NOTIFY_ITEMS);
        self
    }
}

/// Pure-Rust disk usage/activity snapshot.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiskSnapshot {
    pub letter: char,
    pub label: String,
    pub free_bytes: u64,
    pub total_bytes: u64,
    pub busy_pct: f32,
}

/// Pure-Rust per-process resource summary.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProcessMetricSnapshot {
    pub pid: u32,
    pub create_time: u64,
    pub key: String,
    pub display: String,
    pub exe_path: Option<String>,
    pub cpu_pct: f32,
    pub memory_bytes: u64,
    pub protected: bool,
    pub admin: bool,
}

/// Pure-Rust system metrics snapshot (CPU, RAM, GPU, NPU, disk, network, processes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MetricsSnapshot {
    pub cpu_pct: f32,
    pub ram_used_bytes: u64,
    pub ram_total_bytes: u64,
    pub gpu_pct: Option<f32>,
    pub gpu_temp_c: Option<u32>,
    pub npu_pct: Option<f32>,
    pub disk_bps: u64,
    pub net_rx_bps: f64,
    pub net_tx_bps: f64,
    pub disks: Vec<DiskSnapshot>,
    pub top_processes: Vec<ProcessMetricSnapshot>,
}

impl MetricsSnapshot {
    pub fn bounded(mut self) -> Self {
        self.disks.truncate(MAX_METRIC_DISKS);
        self.top_processes.truncate(MAX_METRIC_PROCESSES);
        self
    }
}

/// Pure-Rust Wi-Fi network summary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WifiNetworkSnapshot {
    pub ssid: String,
    pub signal: u32,
    pub secure: bool,
    pub known: bool,
    pub connected: bool,
}

/// Pure-Rust paired Bluetooth device summary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BluetoothDeviceSnapshot {
    pub name: String,
    pub connected: bool,
    pub battery_pct: Option<u8>,
}

/// Pure-Rust power & network connectivity snapshot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PowerNetSnapshot {
    pub on_ac: bool,
    pub battery_pct: Option<u8>,
    pub charging: bool,
    pub saver_on: bool,
    pub battery_minutes: Option<u32>,
    pub online: bool,
    pub wifi_connected: bool,
    pub network_name: String,
    pub signal_bars: u8,
    pub wifi_power: Option<bool>,
    pub bluetooth_power: Option<bool>,
    pub scanning: bool,
    pub location_blocked: bool,
    pub failed_ssid: Option<String>,
    pub networks: Vec<WifiNetworkSnapshot>,
    pub bluetooth_devices: Vec<BluetoothDeviceSnapshot>,
}

impl PowerNetSnapshot {
    pub fn bounded(mut self) -> Self {
        self.networks.truncate(MAX_WIFI_NETWORKS);
        self.bluetooth_devices.truncate(MAX_BLUETOOTH_DEVICES);
        self
    }
}

/// Shared container holding all cross-ABI pure-Rust service hubs.
#[derive(Clone)]
pub struct ServiceHubs {
    pub media: Arc<SubscriberHub<MediaSnapshot>>,
    pub audio: Arc<SubscriberHub<AudioSnapshot>>,
    pub notify: Arc<SubscriberHub<NotifySnapshot>>,
    pub metrics: Arc<SubscriberHub<MetricsSnapshot>>,
    pub power_net: Arc<SubscriberHub<PowerNetSnapshot>>,
}

impl Default for ServiceHubs {
    fn default() -> Self {
        Self::new()
    }
}

impl ServiceHubs {
    pub fn new() -> Self {
        Self {
            media: SubscriberHub::shared(),
            audio: SubscriberHub::shared(),
            notify: SubscriberHub::shared(),
            metrics: SubscriberHub::shared(),
            power_net: SubscriberHub::shared(),
        }
    }

    pub fn shared() -> Arc<Self> {
        Arc::new(Self::new())
    }

    /// Cancels every hub in the container so background workers exit cleanly.
    pub fn cancel_all(&self) {
        self.media.cancel();
        self.audio.cancel();
        self.notify.cancel();
        self.metrics.cancel();
        self.power_net.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    #[test]
    fn subscriber_count_lifecycle_suspends_and_resumes_polling() {
        let hub = SubscriberHub::<MetricsSnapshot>::new();
        let transitions = Arc::new(Mutex::new(Vec::new()));
        let transitions_cb = Arc::clone(&transitions);
        hub.on_activity(Arc::new(move |active| {
            transitions_cb.lock().unwrap().push(active);
        }));

        assert_eq!(hub.subscriber_count(), 0);
        assert!(!hub.is_active());

        let g1 = hub.subscribe();
        assert_eq!(hub.subscriber_count(), 1);
        assert!(hub.is_active());

        let g2 = hub.subscribe();
        assert_eq!(hub.subscriber_count(), 2);
        assert!(hub.is_active());

        drop(g1);
        assert_eq!(hub.subscriber_count(), 1);
        assert!(hub.is_active());

        drop(g2);
        assert_eq!(hub.subscriber_count(), 0);
        assert!(!hub.is_active());

        assert_eq!(*transitions.lock().unwrap(), vec![true, false]);
    }

    #[test]
    fn revision_is_monotonic_and_history_is_bounded() {
        let hub = SubscriberHub::<u32>::with_max_history(3);
        assert_eq!(hub.revision(), 0);
        assert_eq!(hub.snapshot(), None);

        let mut prev = 0;
        for v in 1..=10u32 {
            let rev = hub.publish(v);
            assert!(rev > prev);
            prev = rev;
        }
        assert_eq!(hub.revision(), 10);
        assert_eq!(hub.snapshot_with_revision(), (10, Some(10)));
        assert_eq!(hub.recent_updates(0), vec![(8, 8), (9, 9), (10, 10)]);
        assert_eq!(hub.recent_updates(8), vec![(9, 9), (10, 10)]);

        // Unchanged value does not advance revision when using publish_if_changed.
        assert_eq!(hub.publish_if_changed(10), None);
        assert_eq!(hub.revision(), 10);
        assert_eq!(hub.publish_if_changed(11), Some(11));
    }

    #[test]
    fn cancellation_disables_activity_and_blocks_further_publishes() {
        let hubs = ServiceHubs::new();
        let _g = hubs.media.subscribe();
        assert!(hubs.media.is_active());
        assert!(!hubs.media.is_cancelled());

        let activity_off = Arc::new(AtomicBool::new(false));
        let activity_flag = Arc::clone(&activity_off);
        hubs.media.on_activity(Arc::new(move |active| {
            if !active {
                activity_flag.store(true, Ordering::SeqCst);
            }
        }));

        let r1 = hubs.media.publish(MediaSnapshot { title: "Song".into(), ..Default::default() });
        assert_eq!(r1, 1);

        hubs.cancel_all();
        assert!(hubs.media.is_cancelled());
        assert!(!hubs.media.is_active());
        assert!(activity_off.load(Ordering::SeqCst));
        assert!(!hubs.media.wait_while_inactive(Duration::from_millis(20)));

        // Further publishes are ignored once cancelled.
        let r2 = hubs.media.publish(MediaSnapshot { title: "After".into(), ..Default::default() });
        assert_eq!(r2, r1);
        assert_eq!(hubs.media.snapshot().unwrap().title, "Song");
    }

    #[test]
    fn multi_subscriber_broadcast_runs_callbacks_without_holding_mutex() {
        let hub = SubscriberHub::<MetricsSnapshot>::new();
        let _g1 = hub.subscribe();
        let _g2 = hub.subscribe();

        let hits = Arc::new(AtomicUsize::new(0));
        for expected in 0..3 {
            let hub_ref = hub.clone();
            let hits_ref = Arc::clone(&hits);
            let id = hub.on_update(Arc::new(move |snap, rev| {
                // Re-entrant reads and subscription inside callback must never deadlock.
                assert_eq!(hub_ref.revision(), rev);
                assert_eq!(snap.cpu_pct, 42.5);
                let _reentrant = hub_ref.subscribe();
                assert!(hub_ref.subscriber_count() >= 3);
                hits_ref.fetch_add(1, Ordering::SeqCst);
            }));
            assert!(id.is_some(), "listener {expected} registered");
        }

        let rev = hub.publish(MetricsSnapshot { cpu_pct: 42.5, ..Default::default() });
        assert_eq!(rev, 1);
        assert_eq!(hits.load(Ordering::SeqCst), 3);
        // Temporary subscriptions inside callbacks dropped cleanly.
        assert_eq!(hub.subscriber_count(), 2);
    }

    #[test]
    fn notify_summary_and_snapshot_bounds_and_redaction() {
        let long = "x".repeat(500);
        let redacted = NotifySummary::bounded(1, &long, &long, &long, &long, 1234, true);
        assert_eq!(redacted.app.chars().count(), MAX_NOTIFY_APP_CHARS);
        assert_eq!(redacted.title.chars().count(), MAX_NOTIFY_TITLE_CHARS);
        assert!(redacted.body.is_empty());
        assert!(redacted.redacted);

        let full = NotifySummary::bounded(2, "Mail", "mail.id", "Hello", &long, 5678, false);
        assert_eq!(full.body.chars().count(), MAX_NOTIFY_BODY_CHARS);
        assert!(!full.redacted);

        let many = (0..100).map(|i| NotifySummary { id: i, ..Default::default() }).collect();
        let snap = NotifySnapshot { unread_count: 100, items: many, ..Default::default() }.bounded();
        assert_eq!(snap.items.len(), MAX_NOTIFY_ITEMS);
    }
}
