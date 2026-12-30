//! The graphics device can go away while the app runs: the driver restarts
//! after a hang, is updated, or the GPU is unplugged. Everything made with it
//! is dead then, and every drawing fails (#189). The island's window is told,
//! and the app starts again once there is a working device.

use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_ERROR_DRIVER_INTERNAL_ERROR};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::HRESULT;

use crate::events::WM_APP_GPU_LOST;

/// The island's window; 0 while there is none.
static TARGET: AtomicIsize = AtomicIsize::new(0);
/// A start is never followed by another within this time, so a device that
/// keeps failing can't make the app start over and over.
const MIN_RUN: Duration = Duration::from_secs(60);
/// Maximum in-place recovery retries before falling back to exiting safely.
const MAX_RETRY_ATTEMPTS: u32 = 5;
const BASE_RETRY_MS: u32 = 500;

/// Exponential backoff delay (ms) for in-place GPU device recovery.
/// Returns `None` once `MAX_RETRY_ATTEMPTS` have been exhausted.
pub fn next_retry_ms(attempt: u32) -> Option<u32> {
    (attempt < MAX_RETRY_ATTEMPTS).then(|| BASE_RETRY_MS.saturating_mul(1u32 << attempt))
}

/// Next step after a GPU device-loss event or failed recovery attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryAction {
    Retry { delay_ms: u32, attempt: u32 },
    ReleaseTakeover,
}

/// Pure state machine coordinating shared GPU device-loss recovery, bounded
/// exponential backoff (500..8000 ms across up to 5 attempts), and safe
/// takeover release on exhaustion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpuRecoveryState {
    pub generation: u64,
    pub attempt: u32,
    pub degraded: bool,
    lost: bool,
}

impl Default for GpuRecoveryState {
    fn default() -> Self {
        Self::new(1)
    }
}

impl GpuRecoveryState {
    pub const fn new(generation: u64) -> Self {
        Self { generation, attempt: 0, degraded: false, lost: false }
    }

    pub const fn is_lost(&self) -> bool {
        self.lost
    }

    /// Records a device-lost notification, deduplicating concurrent or repeated
    /// notifications while recovery is already active or degraded.
    pub fn on_device_lost(&mut self) -> Option<RecoveryAction> {
        if self.degraded || self.lost {
            return None;
        }
        self.lost = true;
        self.attempt = 0;
        match next_retry_ms(self.attempt) {
            Some(delay_ms) => Some(RecoveryAction::Retry { delay_ms, attempt: self.attempt }),
            None => {
                self.degraded = true;
                self.lost = false;
                Some(RecoveryAction::ReleaseTakeover)
            }
        }
    }

    /// Applies a recovered shared D3D11 device generation. Returns `true` when
    /// the generation advances or an active lost/degraded state is cleared.
    pub fn on_recovered(&mut self, generation: u64) -> bool {
        if generation < self.generation || (generation == self.generation && !self.lost && !self.degraded) {
            return false;
        }
        self.generation = generation;
        self.attempt = 0;
        self.lost = false;
        self.degraded = false;
        true
    }

    /// Advances the retry counter after a failed recovery attempt, returning
    /// the next backoff delay or `RecoveryAction::ReleaseTakeover` on exhaustion.
    pub fn on_retry_failed(&mut self) -> RecoveryAction {
        self.attempt = self.attempt.saturating_add(1);
        match next_retry_ms(self.attempt) {
            Some(delay_ms) => RecoveryAction::Retry { delay_ms, attempt: self.attempt },
            None => {
                self.degraded = true;
                self.lost = false;
                RecoveryAction::ReleaseTakeover
            }
        }
    }
}

/// Tells `hwnd` from now on.
pub fn tell(hwnd: HWND) {
    TARGET.store(hwnd.0 as isize, Ordering::Relaxed);
}

/// Drawing failed with `code`.
pub fn on_error(code: HRESULT) {
    let target = TARGET.load(Ordering::Relaxed);
    if target != 0 && is_loss(code) {
        let _ = unsafe { PostMessageW(Some(HWND(target as *mut _)), WM_APP_GPU_LOST, WPARAM(0), LPARAM(0)) };
    }
}

/// Whether an error means the device is gone, not that one drawing failed.
fn is_loss(code: HRESULT) -> bool {
    [DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DRIVER_INTERNAL_ERROR, D2DERR_RECREATE_TARGET].contains(&code)
}

/// Whether to start again now: there is a device that works (`works`), and
/// this run is old enough.
pub fn may_restart(ran: Duration, works: bool) -> bool {
    works && ran >= MIN_RUN
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG};

    #[test]
    fn only_a_lost_device_counts_as_lost() {
        assert!(is_loss(HRESULT(0x887A0005_u32 as i32)), "removed");
        assert!(is_loss(HRESULT(0x887A0007_u32 as i32)), "reset");
        assert!(is_loss(HRESULT(0x8899000C_u32 as i32)), "Direct2D asks for a new target");
        assert!(!is_loss(E_FAIL));
        assert!(!is_loss(E_INVALIDARG));
    }

    #[test]
    fn it_waits_for_a_device_and_never_starts_over_and_over() {
        assert!(may_restart(Duration::from_secs(3600), true));
        assert!(!may_restart(Duration::from_secs(3600), false), "the driver isn't back yet");
        assert!(!may_restart(Duration::from_secs(5), true), "it only just started");
    }

    #[test]
    fn retry_backoff_is_exponential_and_bounded() {
        assert_eq!(next_retry_ms(0), Some(500));
        assert_eq!(next_retry_ms(1), Some(1000));
        assert_eq!(next_retry_ms(2), Some(2000));
        assert_eq!(next_retry_ms(3), Some(4000));
        assert_eq!(next_retry_ms(4), Some(8000));
        assert_eq!(next_retry_ms(5), None);
        assert_eq!(next_retry_ms(99), None);
    }

    #[test]
    fn gpu_recovery_state_deduplicates_recovers_mid_backoff_and_releases_on_exhaustion() {
        let mut s = GpuRecoveryState::new(1);
        assert!(!s.is_lost() && !s.degraded && s.generation == 1);

        // Concurrent/repeated device-lost events are deduplicated.
        assert_eq!(s.on_device_lost(), Some(RecoveryAction::Retry { delay_ms: 500, attempt: 0 }));
        assert!(s.is_lost());
        assert_eq!(s.on_device_lost(), None);

        // Backoff progresses 1000 -> 2000 -> recovery mid-backoff resets attempt & bumps generation.
        assert_eq!(s.on_retry_failed(), RecoveryAction::Retry { delay_ms: 1000, attempt: 1 });
        assert_eq!(s.on_retry_failed(), RecoveryAction::Retry { delay_ms: 2000, attempt: 2 });
        assert!(s.on_recovered(2));
        assert_eq!((s.generation, s.attempt, s.is_lost(), s.degraded), (2, 0, false, false));
        // Same-generation healthy re-notification is a no-op; stale generation is ignored.
        assert!(!s.on_recovered(2));
        assert!(!s.on_recovered(1));

        // Exhaustion after 5 attempts degrades and requests takeover release.
        assert_eq!(s.on_device_lost(), Some(RecoveryAction::Retry { delay_ms: 500, attempt: 0 }));
        assert_eq!(s.on_retry_failed(), RecoveryAction::Retry { delay_ms: 1000, attempt: 1 });
        assert_eq!(s.on_retry_failed(), RecoveryAction::Retry { delay_ms: 2000, attempt: 2 });
        assert_eq!(s.on_retry_failed(), RecoveryAction::Retry { delay_ms: 4000, attempt: 3 });
        assert_eq!(s.on_retry_failed(), RecoveryAction::Retry { delay_ms: 8000, attempt: 4 });
        assert_eq!(s.on_retry_failed(), RecoveryAction::ReleaseTakeover);
        assert!(s.degraded && !s.is_lost());
        assert_eq!(s.on_device_lost(), None);
    }
}
