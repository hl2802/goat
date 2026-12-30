// Modules are wired up task by task; remove this allow in Task 17.
#![allow(dead_code)]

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
use std::sync::OnceLock;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::WinRT::{CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions};
use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, IsWindow, PostMessageW};
use windows::System::DispatcherQueueController;
use windows::core::Result;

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

/// Owned by the shell's STA thread, which already pumps messages and owns the dispatcher.
pub struct Island(HWND);

impl Island {
    pub fn attach(dir: PathBuf, device: shell_windows::Win32::Graphics::Direct3D11::ID3D11Device, restricted: bool) -> std::result::Result<Self, String> {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        GOAT_DATA.set(dir).map_err(|_| "Island already initialized")?;
        let _ = TRIAL.set(restricted);
        backup::finish();
        let (cfg, text, error) = app::load_startup_config();
        if let Some(e) = error {
            log::debug(&e.to_string());
        }
        i18n::apply(&cfg.general.language);
        let island = Self(window::overlay::create().map_err(|e| e.to_string())?);
        let (tx, rx) = events::EventSender::new(island.0);
        let graphics = render::device::RenderDevice::from_shell(device).map_err(|e| e.to_string())?;
        let app = app::App::new(cfg, text, tx, rx, graphics).map_err(|e| e.to_string())?;
        window::overlay::attach(island.0, Box::new(app));
        Ok(island)
    }

    pub fn settings(&self) {
        if let Err(e) = unsafe { PostMessageW(Some(self.0), events::WM_APP_SHOW, WPARAM(1), LPARAM(0)) } {
            log::debug(&format!("Island settings: {e}"));
        }
    }
}

impl Drop for Island {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(Some(self.0)).as_bool() && let Err(e) = DestroyWindow(self.0) {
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

