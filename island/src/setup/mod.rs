//! Setting goat up on a PC. There is one program: released as
//! goat-Setup.exe it opens a window that puts a copy of itself where
//! the user wants it; that copy is the app, and can update and remove itself.

#[cfg(any(test, feature = "standalone"))]
pub mod identity;
pub mod install;
#[cfg(any(test, feature = "standalone"))]
pub mod window;

#[cfg(any(test, feature = "standalone"))]
use std::path::{Path, PathBuf};

#[cfg(any(test, feature = "standalone"))]
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
#[cfg(any(test, feature = "standalone"))]
use windows::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories};

#[cfg(any(test, feature = "standalone"))]
use crate::log;

/// Replace the app in the folder that follows, without a window.
pub const UPDATE: &str = "--update";
/// The same for a first install.
#[cfg(any(test, feature = "standalone"))]
pub const INSTALL_TO: &str = "--install-to";
/// From Windows' list of apps.
#[cfg(any(test, feature = "standalone"))]
pub const UNINSTALL: &str = "--uninstall";
/// The same, as a copy outside the folder that follows.
#[cfg(any(test, feature = "standalone"))]
pub const UNINSTALL_FROM: &str = "--uninstall-from";
#[cfg(any(test, feature = "standalone"))]
#[derive(Debug, PartialEq)]
pub enum Job {
    Install,
    InstallTo(PathBuf),
    Update(PathBuf),
    Uninstall,
    UninstallFrom(PathBuf),
}

/// What this start is for; None: it is the app. `args` without the program.
#[cfg(any(test, feature = "standalone"))]
pub fn job(exe: &Path, args: &[String]) -> Option<Job> {
    if crate::store::STORE {
        return None;
    }
    let folder = || args.get(1).map(PathBuf::from).filter(|p| p.is_absolute());
    match args.first().map(String::as_str) {
        Some(UPDATE) => folder().map(Job::Update),
        Some(INSTALL_TO) => folder().map(Job::InstallTo),
        Some(UNINSTALL) => Some(Job::Uninstall),
        Some(UNINSTALL_FROM) => folder().map(Job::UninstallFrom),
        Some(_) => None,
        // Browsers add a number to a second download's name.
        None => exe.file_stem().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("setup")).then_some(Job::Install),
    }
}

/// Does it; the exit code.
#[cfg(any(test, feature = "standalone"))]
pub fn run(job: Job) -> i32 {
    // What is loaded later comes from System32 too (see build.rs).
    if let Err(e) = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) } {
        log::debug(&format!("setup: {e}"));
        return 1;
    }
    if !matches!(job, Job::Install | Job::UninstallFrom(_)) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
    }
    let done = match job {
        Job::Install => window::show(window::Page::install()),
        Job::UninstallFrom(dir) => window::show(window::Page::remove(dir)),
        Job::InstallTo(dir) => install::install(&dir, false).map(|_| ()),
        Job::Update(dir) => install::update(&dir),
        Job::Uninstall => install::leave_and_uninstall(),
    };
    match done {
        Ok(()) => 0,
        Err(e) => {
            log::debug(&format!("setup: {e}"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(exe: &str, args: &[&str]) -> Option<Job> {
        job(Path::new(exe), &args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
    }

    #[test]
    #[cfg_attr(feature = "store", ignore = "the Store sets it up")]
    fn the_download_installs_and_the_copy_is_the_app() {
        assert_eq!(asked(r"C:\D\goat-Setup.exe", &[]), Some(Job::Install));
        assert_eq!(asked(r"C:\D\goat-setup (2).exe", &[]), Some(Job::Install));
        assert_eq!(asked(r"C:\Setup\goat.exe", &[]), None);
        assert_eq!(asked(r"C:\P\goat.exe", &["--settings"]), None);
    }

    #[test]
    #[cfg_attr(feature = "store", ignore = "the Store sets it up")]
    fn folders_must_be_whole_paths() {
        assert_eq!(asked(r"C:\T\goat-Setup.exe", &[UPDATE, r"D:\P"]), Some(Job::Update(r"D:\P".into())));
        assert_eq!(asked(r"C:\T\goat-Setup.exe", &[UPDATE]), None);
        assert_eq!(asked(r"C:\T\goat-Setup.exe", &[UNINSTALL_FROM, "P"]), None);
        assert_eq!(asked(r"C:\T\goat-Setup.exe", &["--trust"]), None);
    }
}
