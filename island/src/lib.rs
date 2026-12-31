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

