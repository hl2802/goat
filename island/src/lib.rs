#[macro_use]
mod i18n;
mod ai;
mod app;
mod autostart;
mod backup;
mod calendar;
mod clipboard;
mod controls;
mod notes;
mod notifications;
mod config;
mod events;
mod kept;
mod launch;
mod layout;
mod log;
mod monitors;
mod music;
mod net;
mod panels;
mod settings;
mod shelf;
mod setup;
mod store;
mod support;
mod taskbar;
mod popups;
mod presence;
mod preview;
mod rating;
mod render;
mod screentime;
mod search;
mod taskmgr;
mod todo;
mod tools;
mod ui;
mod update;
mod wallpaper;
mod widgets;
mod window;
mod winver;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::WinRT::{CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions};
use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, IsWindow, PostMessageW, SendMessageW, WM_APP};
use windows::System::DispatcherQueueController;
use windows::core::Result;

pub use clipboard::store::{LegacyPrivateReport, purge_legacy_private, scan_legacy_private};
pub use clipboard::watch::{ClipboardPolicyState, ClipboardPolicySync};
// Wired in M3-Integration / M4:
pub use music::{AudioProvider, MediaProvider, MediaSnapshot, MusicAction};
pub use notifications::{NotifProvider, store::NotifItem};
pub use render::lost::{GpuRecoveryState, RecoveryAction};
pub use support::{CapabilityMatrix, CapabilityProbe, CapabilityStatus, ControlKind, LOCATION_SETTINGS_URI};
pub use taskmgr::sys::{
    MetricsProvider, MetricsSession, SharedMetricsSnapshot, set_shared_metrics_provider, shared_metrics_provider,
};

#[cfg(feature = "standalone")]
pub mod standalone {
    pub use crate::launch::{let_screens_settle, opens_settings};
    pub use crate::setup::{Job, job, run};
    pub use crate::store::come_back_after_updates;
    pub use crate::taskbar::explorer::recover_at_startup;
    pub use crate::taskbar::watchdog::{run as run_watchdog, watchdog_pid};

    pub fn attach_standalone() -> std::result::Result<(isize, bool), String> {
        let (cfg, text, _) = crate::app::load_startup_config();
        let takes_over = crate::taskbar::takes_over(&cfg.taskbar);
        let hwnd = crate::window::overlay::create().map_err(|e| e.to_string())?;
        let (tx, rx) = crate::events::EventSender::new(hwnd);
        let dev = crate::render::device::RenderDevice::new().map_err(|e| e.to_string())?;
        let app = crate::app::App::new(cfg, text, tx, rx, dev).map_err(|e| e.to_string())?;
        crate::window::overlay::attach(hwnd, Box::new(app));
        Ok((hwnd.0 as isize, takes_over))
    }
}

pub const WM_APP_CLIP_SYNC: u32 = WM_APP + 19;
pub const WM_APP_SHELL_GPU_LOST: u32 = WM_APP + 20;
pub(crate) const WM_APP_GPU_GENERATION: u32 = WM_APP + 21;
pub(crate) const WM_APP_PURGE_LEGACY_CLIP: u32 = WM_APP + 22;
pub(crate) const WM_APP_SESSION_LOCK: u32 = WM_APP + 23;
pub const WM_APP_OPEN_ISLAND_SETTINGS: u32 = WM_APP + 24;
pub const WM_APP_SHELL_QUIT: u32 = WM_APP + 25;

/// All 15 Dynamic Island panel IDs and their default English labels.
pub const ISLAND_PANELS: &[(&str, &str)] = &[
    ("music", "Music"),
    ("search", "Search"),
    ("ai", "AI"),
    ("calendar", "Calendar"),
    ("todo", "Todo"),
    ("notes", "Notes"),
    ("widgets", "Widgets"),
    ("wallpapers", "Wallpapers"),
    ("tools", "Tools"),
    ("shelf", "Shelf"),
    ("taskmgr", "Task Manager"),
    ("screentime", "Screen Time"),
    ("clipboard", "Clipboard"),
    ("notifications", "Notifications"),
    ("controls", "Controls"),
];

/// Snapshot of Dynamic Island settings exposed to the unified GOAT Settings window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IslandSettingsSnapshot {
    pub follow: String,
    pub hide_in_fullscreen: bool,
    pub fullscreen_clock: bool,
    pub dodge_slim: bool,
    pub reserve: bool,
    pub idle: String,
    pub clock_date: String,
    pub music_line: bool,
    pub music_title: bool,
    pub theme: String,
    pub windows_accent: bool,
    pub solid: bool,
    pub shape_hanging: bool,
    pub open_on_click: bool,
    pub island_key: String,
    pub popup_volume: bool,
    pub popup_mic: bool,
    pub popup_caps_lock: bool,
    pub popup_brightness: bool,
    pub popup_bluetooth: bool,
    pub popup_bluetooth_gone: bool,
    pub popup_wifi: bool,
    pub popup_notifications: bool,
    pub panels: Vec<String>,
    pub music_lyrics: bool,
    pub music_closed_lyrics: bool,
    pub music_pin_closed_lyrics: bool,
    pub music_tint: bool,
    pub music_clock: bool,
    pub music_icons_only: bool,
    pub calendar_notes: bool,
    pub clipboard_paste_on_click: bool,
    pub notif_enabled: bool,
    pub notif_without_banners: bool,
}

fn snapshot_from_config(c: &config::Config) -> IslandSettingsSnapshot {
    use config::{ClockDate, Dodge, FollowMode, Idle, OpenOn, Shape};
    let island_key = if c.island.key.is("alt+`") {
        "alt+`"
    } else if c.island.key.is("ctrl+shift+space") {
        "ctrl+shift+space"
    } else if c.island.key.is("off") {
        "off"
    } else {
        ""
    };
    IslandSettingsSnapshot {
        follow: match c.general.follow {
            FollowMode::Primary => "primary",
            FollowMode::Other => "other",
            _ => "follow",
        }
        .into(),
        hide_in_fullscreen: c.island.hide_in_fullscreen,
        fullscreen_clock: c.island.fullscreen_clock,
        dodge_slim: c.island.dodge == Dodge::Slim,
        reserve: c.island.reserve,
        idle: match c.island.idle {
            Idle::Clock => "clock",
            Idle::Line => "line",
            Idle::Pill => "pill",
            Idle::Hidden => "hidden",
        }
        .into(),
        clock_date: match c.island.clock_date {
            ClockDate::None => "none",
            ClockDate::Weekday => "weekday",
            ClockDate::Day => "day",
            ClockDate::Short => "short",
            ClockDate::Iso => "iso",
        }
        .into(),
        music_line: c.island.music_line,
        music_title: c.island.music_title,
        theme: c.theme.clone(),
        windows_accent: c.general.windows_accent,
        solid: c.island.solid,
        shape_hanging: c.island.shape == Shape::Hanging,
        open_on_click: c.island.open_on == OpenOn::Click,
        island_key: island_key.into(),
        popup_volume: c.popups.volume,
        popup_mic: c.popups.mic,
        popup_caps_lock: c.popups.caps_lock,
        popup_brightness: c.popups.brightness,
        popup_bluetooth: c.popups.bluetooth,
        popup_bluetooth_gone: c.popups.bluetooth_gone,
        popup_wifi: c.popups.wifi,
        popup_notifications: c.popups.notifications,
        panels: c.panels.clone(),
        music_lyrics: c.music.lyrics,
        music_closed_lyrics: c.music.closed_lyrics,
        music_pin_closed_lyrics: c.music.pin_closed_lyrics,
        music_tint: c.music.tint,
        music_clock: c.music.clock,
        music_icons_only: c.music.icons_only,
        calendar_notes: c.calendar.notes,
        clipboard_paste_on_click: c.clipboard.paste_on_click,
        notif_enabled: c.notifications.enabled,
        notif_without_banners: c.notifications.without_banners,
    }
}

pub fn read_island_settings() -> IslandSettingsSnapshot {
    let (cfg, _, _) = app::load_startup_config();
    snapshot_from_config(&cfg)
}

pub fn save_island_setting(table: &str, key: &str, toml_value: &str) -> std::result::Result<IslandSettingsSnapshot, String> {
    let cfg = settings::edit::save_key(table, key, toml_value).map_err(|e| e.to_string())?;
    Ok(snapshot_from_config(&cfg))
}

pub fn toggle_island_panel(panel: &str) -> std::result::Result<IslandSettingsSnapshot, String> {
    let (cur, _, _) = app::load_startup_config();
    let on = !cur.panels.iter().any(|p| p == panel);
    let next = settings::model::toggle_panel(&cur.panels, panel, on);
    let val = settings::edit::toml_array(&next);
    let cfg = settings::edit::save_key("", "panels", &val).map_err(|e| e.to_string())?;
    Ok(snapshot_from_config(&cfg))
}

pub fn island_data_dir() -> PathBuf {
    config::data_dir()
}

pub(crate) type PendingDeviceSlot = Arc<Mutex<Option<(shell_windows::Win32::Graphics::Direct3D11::ID3D11Device, u64)>>>;
pub(crate) type PurgeResultSlot = Arc<Mutex<Option<std::result::Result<LegacyPrivateReport, String>>>>;

static GOAT_DATA: OnceLock<PathBuf> = OnceLock::new();
static TRIAL: OnceLock<bool> = OnceLock::new();

fn is_goat_island() -> bool {
    GOAT_DATA.get().is_some()
}

pub(crate) fn is_trial() -> bool {
    TRIAL.get().copied().unwrap_or(false)
}

/// Applies any pending unified backup restore in `island_dir` (and its parent shell dir)
/// before the shell loads `config.toml`. Safe to call even when `Island` is not yet attached.
pub fn finish_pending_restore(island_dir: &std::path::Path) -> bool {
    backup::finish_bootstrap(island_dir)
}

#[derive(Clone, Default)]
pub struct IslandProviders {
    pub notif: Option<Arc<dyn NotifProvider>>,
    pub media: Option<Arc<dyn MediaProvider>>,
    pub audio: Option<Arc<dyn AudioProvider>>,
    pub metrics: Option<Arc<dyn MetricsProvider>>,
}

/// Owned by the shell's STA thread, which already pumps messages and owns the dispatcher.
pub struct Island {
    hwnd: HWND,
    pending_device: PendingDeviceSlot,
    purge_result: PurgeResultSlot,
    has_metrics: bool,
    pending_lock: std::rc::Rc<std::cell::Cell<Option<bool>>>,
}

impl Island {
    pub fn attach(
        dir: PathBuf,
        device: shell_windows::Win32::Graphics::Direct3D11::ID3D11Device,
        generation: u64,
        host_hwnd: isize,
        restricted: bool,
        clip_sync: Arc<dyn ClipboardPolicySync>,
    ) -> std::result::Result<Self, String> {
        Self::attach_with_providers(dir, device, generation, host_hwnd, restricted, clip_sync, IslandProviders::default())
    }

    pub fn attach_with_providers(
        dir: PathBuf,
        device: shell_windows::Win32::Graphics::Direct3D11::ID3D11Device,
        generation: u64,
        host_hwnd: isize,
        restricted: bool,
        clip_sync: Arc<dyn ClipboardPolicySync>,
        providers: IslandProviders,
    ) -> std::result::Result<Self, String> {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        GOAT_DATA.set(dir).map_err(|_| "Island already initialized")?;
        let _ = TRIAL.set(restricted);
        backup::finish();
        let (mut cfg, mut text, error) = app::load_startup_config();
        if let Some(e) = error {
            log::debug(&e.to_string());
        }
        if !restricted {
            let canonical_enabled = clip_sync.state().enabled;
            if cfg.clipboard.sync_enabled(canonical_enabled) {
                let val = if canonical_enabled { "true" } else { "false" };
                match settings::edit::save_key("clipboard", "enabled", val) {
                    Ok(_) => {
                        text = std::fs::read_to_string(config::config_path()).ok();
                    }
                    Err(e) => log::debug(&format!("Island clipboard reconcile: {e}")),
                }
            }
        }
        i18n::apply(&cfg.general.language);
        let hwnd = window::overlay::create().map_err(|e| e.to_string())?;
        let (tx, rx) = events::EventSender::new(hwnd);
        let graphics = render::device::RenderDevice::from_shell_with_generation(device, generation).map_err(|e| e.to_string())?;
        let pending_device: PendingDeviceSlot = Arc::new(Mutex::new(None));
        let purge_result: PurgeResultSlot = Arc::new(Mutex::new(None));
        let has_metrics = providers.metrics.is_some();
        set_shared_metrics_provider(providers.metrics.clone());
        let app = match app::App::new_attached(
            cfg,
            text,
            tx,
            rx,
            graphics,
            host_hwnd,
            clip_sync,
            pending_device.clone(),
            purge_result.clone(),
            providers,
        ) {
            Ok(app) => app,
            Err(e) => {
                set_shared_metrics_provider(None);
                return Err(e.to_string());
            }
        };
        let pending_lock = app.pending_lock.clone();
        window::overlay::attach(hwnd, Box::new(app));
        Ok(Self { hwnd, pending_device, purge_result, has_metrics, pending_lock })
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd.0 as isize
    }

    pub fn set_session_locked(&self, locked: bool) {
        // The window message is only a wake-up. Its sender cannot supply an unlock state.
        self.pending_lock.set(Some(locked));
        unsafe { SendMessageW(self.hwnd, WM_APP_SESSION_LOCK, Some(WPARAM(0)), Some(LPARAM(0))) };
    }

    pub fn settings(&self) {
        if let Err(e) = unsafe { PostMessageW(Some(self.hwnd), events::WM_APP_SHOW, WPARAM(1), LPARAM(0)) } {
            log::debug(&format!("Island settings: {e}"));
        }
    }

    pub fn notify_clipboard_sync(&self) {
        if unsafe { IsWindow(Some(self.hwnd)).as_bool() }
            && let Err(e) = unsafe { PostMessageW(Some(self.hwnd), WM_APP_CLIP_SYNC, WPARAM(0), LPARAM(0)) }
        {
            log::debug(&format!("Island clipboard sync notify: {e}"));
        }
    }

    pub fn set_clipboard_enabled(&self, enabled: bool) -> std::result::Result<(), String> {
        let val = if enabled { "true" } else { "false" };
        settings::edit::save_key("clipboard", "enabled", val).map_err(|e| e.to_string())?;
        self.notify_clipboard_sync();
        Ok(())
    }

    pub fn recover_device(
        &self,
        device: shell_windows::Win32::Graphics::Direct3D11::ID3D11Device,
        generation: u64,
    ) -> std::result::Result<bool, String> {
        if !unsafe { IsWindow(Some(self.hwnd)).as_bool() } {
            return Err("Island window is no longer valid".into());
        }
        *self.pending_device.lock().unwrap_or_else(|e| e.into_inner()) = Some((device, generation));
        let res = unsafe { SendMessageW(self.hwnd, WM_APP_GPU_GENERATION, Some(WPARAM(0)), Some(LPARAM(0))) };
        Ok(res.0 != 0)
    }

    pub fn purge_legacy_private(&self) -> std::result::Result<LegacyPrivateReport, String> {
        if !unsafe { IsWindow(Some(self.hwnd)).as_bool() } {
            let clip_dir = config::data_dir().join("clipboard");
            return purge_legacy_private(&clip_dir.join("history.json"), &clip_dir.join("images")).map_err(|e| e.to_string());
        }
        *self.purge_result.lock().unwrap_or_else(|e| e.into_inner()) = None;
        unsafe {
            let _ = SendMessageW(self.hwnd, WM_APP_PURGE_LEGACY_CLIP, Some(WPARAM(0)), Some(LPARAM(0)));
        }
        self.purge_result
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .unwrap_or_else(|| Err("Island did not process legacy clipboard purge".into()))
    }
}

impl Drop for Island {
    fn drop(&mut self) {
        if self.has_metrics {
            set_shared_metrics_provider(None);
        }
        unsafe {
            if IsWindow(Some(self.hwnd)).as_bool() && let Err(e) = DestroyWindow(self.hwnd) {
                log::debug(&format!("Closing Island: {e}"));
            }
        }
        ui::app_icons::clear();
    }
}

/// What windows with glass need on their thread. Keep it while they are there.
pub fn ui_thread() -> Result<DispatcherQueueController> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        // Drag-out of clipboard items needs OLE on the UI thread.
        windows::Win32::System::Ole::OleInitialize(None)?;
        // The compositor needs a DispatcherQueue on this (UI) thread.
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })
    }
}

