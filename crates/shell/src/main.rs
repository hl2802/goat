#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod acts;
mod app;
mod clips;
mod drop;
mod guard;
mod icons;
mod input;
mod install;
mod startup;
mod jobs;
mod layout;
mod overlay;
mod pick;
mod render;
mod search;
mod state;
mod surface;
mod take;
mod ui;
mod uia;
mod update;
mod views;
mod win;

use goat_platform::{taskbar, util};
use std::time::{Duration, Instant};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::UI::HiDpi::*;

const HELP: &str = "goat [option]
  (nothing)            start, or open the settings of the running copy
  --try                start beside the Windows taskbar: nothing is hidden, no keys are taken
  --safe-mode          minimal mode: no taskbar takeover, global hotkeys, or clipboard capture
  --restart            gracefully stop the running copy and start a fresh instance
  --diagnostics        print a redacted diagnostic summary without modifying system state
  --reset-settings --yes  back up and reset config.toml files (preserves notes and tasks)
  --quit               end the running copy
  --restore            bring the Windows taskbar back
  --enable-startup     start goat at sign-in for this user
  --install            copy to your programs, with a shortcut
  --uninstall          remove that copy
  --version";

/// How long to wait for Explorer where there is nothing else to do.
const PATIENCE: Duration = Duration::from_secs(2);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map_or("", |s| s.as_str());
    let first = arg(0);
    if matches!(first, "--enable-startup" | "--render" | "--help" | "-h" | "/?" | "--version" | "--diagnostics" | "--reset-settings" | "--handover") {
        // A program without a console can still write to the one it was started from.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
    let end = |r: windows::core::Result<()>| {
        if let Err(e) = r {
            install::failed(&e);
            std::process::exit(1);
        }
    };
    use windows::Win32::System::LibraryLoader::{SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32};
    end(unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) });
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    goat_core::i18n::set_language(util::system_look().language);
    match first {
        "" | "--try" | "--safe-mode" => run(first == "--try", first == "--safe-mode"),
        "--restart" => {
            if let Some(pid) = win::call(win::Call::Quit) {
                if !guard::ended(pid, Duration::from_secs(10)) {
                    std::process::exit(1);
                }
            }
            run(false, arg(1) == "--safe-mode");
        }
        "--diagnostics" => println!("{}", diagnostics_report(&util::data_dir())),
        "--reset-settings" => {
            if let Err(e) = reset_settings_in(&util::data_dir(), arg(1) == "--yes") {
                eprintln!("{e}");
                std::process::exit(2);
            }
            println!("Settings backed up and reset. Start goat to apply defaults.");
        }
        "--render" => {
            if let Err(e) = render::run(&args[1..]) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "--guard" => guard::detach_arg(arg(1)),
        "--watch" => guard::watch_arg(arg(1)),
        "--restore" => taskbar::restore(),
        "--quit" => {
            // Come back only when it is gone, so that whatever follows can start a new one.
            if let Some(pid) = win::call(win::Call::Quit) {
                if !guard::ended(pid, Duration::from_secs(10)) {
                    std::process::exit(1);
                }
            }
            let data_dir = util::data_dir();
            let mut tracker = goat_core::store::CrashTracker::load_from(&data_dir);
            if tracker.persistent_safe_mode || !tracker.recent_crashes.is_empty() {
                tracker.clear_safe_mode();
                let _ = tracker.save_to(&data_dir);
            }
        }
        "--enable-startup" => {
            use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
            end(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok() });
            if let Err(e) = install::set_autostart(true) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "--install" => end(install::install()),
        "--uninstall" => end(install::uninstall()),
        "--claude-statusline" => install::claude_line(),
        "--handover" => {
            if let Err(e) = update::handover_with_nonce(arg(1), arg(2), arg(3)) {
                eprintln!("{e}");
                std::process::exit(2);
            }
        }
        "--version" => println!("{} {}", goat_core::APP, env!("CARGO_PKG_VERSION")),
        "--help" | "-h" | "/?" => println!("{HELP}"),
        other => {
            eprintln!("unknown option: {other}\n{HELP}");
            std::process::exit(2);
        }
    }
}

// Only remove a directory that this process created exclusively.
fn create_trial_dir(root: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    for attempt in 0..32 {
        let dir = root.join(format!("goat-try-{}-{attempt}", std::process::id()));
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

fn run(trial: bool, safe_mode: bool) {
    let since = Instant::now();
    while !guard::alone() {
        // The other copy may be about to end. Then this one takes its place.
        match win::call(win::Call::Show) {
            Some(pid) if !guard::ended(pid, Duration::from_millis(1500)) => return,
            _ if since.elapsed() > Duration::from_secs(5) => return,
            _ => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    let trial_dir = if trial {
        let dir = create_trial_dir(&std::env::temp_dir()).unwrap_or_else(|e| {
            install::failed(&windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e.to_string()));
            std::process::exit(1);
        });
        util::set_data_dir(dir.clone());
        Some(dir)
    } else {
        None
    };
    if !trial {
        // Apply any staged unified backup before the shell loads config.toml.
        goat_island::finish_pending_restore(&util::data_dir().join("Island"));
    }
    let tracker = if trial { goat_core::store::CrashTracker::default() } else { goat_core::store::CrashTracker::load_from(&util::data_dir()) };
    let persistent_safe_mode = !trial && tracker.persistent_safe_mode;
    let effective_safe_mode = safe_mode || persistent_safe_mode;
    let var = |k: &str| std::env::var(k).ok();
    let screens = var("GOAT_SCREEN").map_or(0, |s| s.split(',').filter_map(|n| n.trim().parse::<u32>().ok()).filter(|n| *n < 32).fold(0, |bits, n| bits | 1 << n));
    let how = app::Run { trial, safe_mode: effective_safe_mode, persistent_safe_mode, hands_off: var("GOAT_TEST").is_some(), screens };
    if effective_safe_mode {
        taskbar::give_back(PATIENCE);
    } else if !trial {
        // A copy that did not end properly may have left the taskbar hidden.
        taskbar::give_back(PATIENCE);
        guard::start();
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let text = format!("{} {}\n{p}\n{}\n", goat_core::APP, env!("CARGO_PKG_VERSION"), std::backtrace::Backtrace::force_capture());
        let _ = std::fs::write(util::data_dir().join("crash.txt"), text);
        before(p);
    }));
    let result = std::panic::catch_unwind(|| app::start(how));
    if let Some(d) = trial_dir {
        let _ = std::fs::remove_dir_all(d);
    }
    match result {
        Ok(Ok(())) => {
            if !trial {
                let data_dir = util::data_dir();
                let mut tracker = goat_core::store::CrashTracker::load_from(&data_dir);
                if !tracker.persistent_safe_mode && !tracker.recent_crashes.is_empty() {
                    tracker.clear_streak();
                    let _ = tracker.save_to(&data_dir);
                }
            }
        }
        Ok(Err(e)) => {
            taskbar::give_back(PATIENCE);
            install::failed(&e);
            std::process::exit(1);
        }
        Err(_) => {
            taskbar::give_back(PATIENCE);
            std::process::exit(guard::PANIC as i32);
        }
    }
}

/// Redacted diagnostic summary: never prints secrets, clipboard items, notes, or URLs.
fn diagnostics_report(data_dir: &std::path::Path) -> String {
    let cfg = goat_core::config::Config::load(&data_dir.join("config.toml"));
    let tracker = goat_core::store::CrashTracker::load_from(data_dir);
    let (working_set_bytes, handle_count) = state::process_memory_and_handles();
    let mode = state::runtime_mode(false, tracker.persistent_safe_mode, cfg.general.replace_taskbar);
    let capabilities = goat_core::support::CapabilityMatrix::default();
    let snap = state::DiagnosticsSnapshot {
        version: env!("CARGO_PKG_VERSION"),
        arch: std::env::consts::ARCH,
        windows_build: state::windows_build_string(),
        mode,
        performance_profile: state::profile_name(cfg.performance.profile),
        auto_adapt: cfg.performance.auto_adapt,
        d3d11_generation: 0,
        d3d11_recoveries: 0,
        hook_healthy: !tracker.persistent_safe_mode,
        conflict_count: tracker.recent_crashes.len(),
        refusal_count: 0,
        working_set_bytes,
        handle_count,
        shell_config_exists: data_dir.join("config.toml").exists(),
        island_config_exists: data_dir.join("Island").join("config.toml").exists(),
        crash_log_exists: data_dir.join("crash.txt").exists(),
        persistent_safe_mode: tracker.persistent_safe_mode,
        crash_streak_count: tracker.recent_crashes.len(),
        update_check_enabled: update::CHECK_UPDATES_ENABLED,
        auto_install_enabled: update::AUTO_INSTALL_ENABLED,
        capabilities,
    };
    state::format_diagnostics_report(&snap)
}

/// Backs up and removes `config.toml` and `Island/config.toml` only when `confirmed` (`--yes`).
/// Never removes notes, tasks, reminders, or unrelated files.
fn reset_settings_in(data_dir: &std::path::Path, confirmed: bool) -> Result<(), String> {
    if !confirmed {
        return Err("Refusing to reset settings without confirmation. Run: goat.exe --reset-settings --yes".into());
    }
    let backup_dir = data_dir.join(format!("before-reset-{}", util::now()));
    std::fs::create_dir_all(&backup_dir).map_err(|e| format!("Failed to create backup dir: {e}"))?;
    let targets = [
        (data_dir.join("config.toml"), backup_dir.join("config.toml")),
        (data_dir.join("Island").join("config.toml"), backup_dir.join("island-config.toml")),
    ];
    for (src, dst) in &targets {
        if src.exists() {
            std::fs::copy(src, dst).map_err(|e| format!("Failed to back up {}: {e}", src.display()))?;
            std::fs::remove_file(src).map_err(|e| format!("Failed to reset {}: {e}", src.display()))?;
        }
    }
    let mut tracker = goat_core::store::CrashTracker::load_from(data_dir);
    if tracker.persistent_safe_mode || !tracker.recent_crashes.is_empty() {
        tracker.clear_safe_mode();
        tracker.save_to(data_dir).map_err(|e| format!("Failed to reset crash state: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod cli_tests {
    use super::*;

    #[test]
    fn trial_never_reuses_existing_data() {
        let root = create_trial_dir(&std::env::temp_dir()).unwrap();
        let first = create_trial_dir(&root).unwrap();
        std::fs::write(first.join("keep"), "original").unwrap();
        let second = create_trial_dir(&root).unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read_to_string(first.join("keep")).unwrap(), "original");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reset_settings_requires_yes_and_preserves_user_lists() {
        let dir = create_trial_dir(&std::env::temp_dir()).unwrap();
        std::fs::create_dir_all(dir.join("Island")).unwrap();
        std::fs::write(dir.join("config.toml"), "[general]\nreplace_taskbar = false\n").unwrap();
        std::fs::write(dir.join("todos.json"), r#"[{"text":"keep me"}]"#).unwrap();
        std::fs::write(dir.join("Island").join("config.toml"), "theme = \"black\"\n").unwrap();

        let mut tracker = goat_core::store::CrashTracker::default();
        tracker.record_crash(10);
        tracker.record_crash(20);
        tracker.record_crash(30);
        tracker.save_to(&dir).unwrap();

        assert!(reset_settings_in(&dir, false).is_err());
        assert!(dir.join("config.toml").exists());

        assert!(reset_settings_in(&dir, true).is_ok());
        assert!(!dir.join("config.toml").exists());
        assert!(!dir.join("Island").join("config.toml").exists());
        assert!(dir.join("todos.json").exists(), "user tasks must not be deleted");
        assert!(!goat_core::store::CrashTracker::load_from(&dir).persistent_safe_mode);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn diagnostics_report_is_redacted_and_includes_version() {
        let dir = create_trial_dir(&std::env::temp_dir()).unwrap();
        std::fs::create_dir_all(dir.join("Island").join("clipboard")).unwrap();
        std::fs::write(dir.join("config.toml"), "[feeds]\ngithub = \"secret-gh-user\"\ncalendars = [\"https://secret.example/private.ics\"]\n").unwrap();
        std::fs::write(dir.join("stash.json"), r#"{"items":[{"id":1,"at":1,"pinned":false,"kind":{"Text":"hunter2-clipboard-secret"}}],"next":1}"#).unwrap();
        std::fs::write(dir.join("Island").join("clipboard").join("history.json"), r#"[{"id":1,"kind":"Text","text":"island-secret-pw","files":[],"image_file":null,"pinned":false,"at_ms":1,"private":true}]"#).unwrap();
        std::fs::write(dir.join("todos.json"), r#"[{"text":"Secret Window Title"}]"#).unwrap();
        std::fs::write(dir.join("crash.txt"), "C:\\Users\\SecretUser\\crash").unwrap();

        let report = diagnostics_report(&dir);
        for forbidden in [
            dir.to_string_lossy().as_ref(),
            "secret-gh-user",
            "https://secret.example/private.ics",
            "hunter2-clipboard-secret",
            "island-secret-pw",
            "Secret Window Title",
            "SecretUser",
        ] {
            assert!(!report.contains(forbidden), "redaction violation: {forbidden:?} leaked in {report}");
        }
        assert!(report.contains(env!("CARGO_PKG_VERSION")));
        assert!(report.contains("arch: "));
        assert!(report.contains("windows_build: "));
        assert!(report.contains("mode: Coexist"));
        assert!(report.contains("performance_profile: Balanced"));
        assert!(report.contains("d3d11_generation: "));
        assert!(report.contains("d3d11_recoveries: "));
        assert!(report.contains("hook_health: "));
        assert!(report.contains("capability_summary: "));
        assert!(report.contains("conflict_count: "));
        assert!(report.contains("refusal_count: "));
        assert!(report.contains("process_working_set_mb: "));
        assert!(report.contains("process_handles: "));
        assert!(report.contains("auto_install_enabled: false"));
        assert!(report.contains("persistent_safe_mode: false"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
