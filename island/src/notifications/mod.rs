//! Windows notifications mirrored into the island.

pub mod listener;
pub mod windows_settings;
pub mod panel;
pub mod store;
pub mod swipe;

use std::any::Any;
use std::sync::Arc;
use store::NotifItem;

/// Shared pure-Rust notification provider bridge (implemented by Shell over `ServiceHubs::notify`,
/// or `None` when Island runs standalone with its own WinRT `Listener`).
pub trait NotifProvider: Send + Sync {
    /// Registers an active subscriber; dropping the returned guard decrements `subscriber_count`
    /// and suspends shared polling when `subscriber_count == 0`.
    fn subscribe(&self) -> Box<dyn Any + Send + Sync>;
    /// Registers a push callback invoked when notifications change; dropping the returned token
    /// unregisters the listener.
    fn on_update(&self, cb: Arc<dyn Fn(Vec<NotifItem>) + Send + Sync>) -> Option<Box<dyn Any + Send + Sync>>;
    fn access_granted(&self) -> Option<bool>;
    fn snapshot(&self) -> Option<Vec<NotifItem>>;
    fn dismiss(&self, id: u32);
    fn dismiss_all(&self, ids: Vec<u32>);
    fn set_dnd(&self, on: bool);
}
