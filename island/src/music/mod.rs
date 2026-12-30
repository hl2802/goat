//! Music: the media session (any app that publishes to Windows' media
//! controls — browsers, Spotify, media players), its timeline, and the panel.

use std::any::Any;
use std::sync::Arc;

pub mod empty;
pub mod lyrics;
pub mod newsong;
pub mod panel;
pub mod session;
pub mod timeline;

/// Shared media session provider bridge (implemented by Shell over `ServiceHubs::media`,
/// or `None` when Island runs standalone `MusicService`).
pub trait MediaProvider: Send + Sync {
    /// Registers an active subscriber; dropping the returned guard decrements `subscriber_count`
    /// and suspends shared GSMTC polling/handlers when `subscriber_count == 0`.
    fn subscribe(&self) -> Box<dyn Any + Send + Sync>;
    /// Registers a push callback invoked when the media snapshot updates.
    fn on_update(&self, cb: Arc<dyn Fn(Option<MediaSnapshot>) + Send + Sync>) -> Option<Box<dyn Any + Send + Sync>>;
    fn snapshot(&self) -> Option<MediaSnapshot>;
    fn act(&self, action: MusicAction);
    fn set_player(&self, player: &str);
}

/// Shared audio volume provider bridge (implemented by Shell over `ServiceHubs::audio`).
pub trait AudioProvider: Send + Sync {
    fn subscribe(&self) -> Box<dyn Any + Send + Sync>;
    fn master_volume(&self) -> Option<(f32, bool)>;
    fn set_master_volume(&self, level: f32) -> Result<(), String>;
    fn set_master_mute(&self, muted: bool) -> Result<(), String>;
    fn set_app_volume(&self, exe: &str, level: f32) -> Result<(), String>;
    fn set_app_mute(&self, exe: &str, muted: bool) -> Result<(), String>;
}

/// What the music panel needs to know about the session being shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaSnapshot {
    pub app_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    /// When `position_ms` was true, in `GetTickCount64` milliseconds.
    pub updated_at_ms: u64,
    pub rate: f64,
    /// Encoded thumbnail (PNG/JPEG), present when the track has art.
    pub art: Option<std::sync::Arc<Vec<u8>>>,
    /// The player said it can't jump to another place in the track (#244).
    pub no_seek: bool,
    /// Which of the open players this is, and how many there are (#261).
    pub player: usize,
    pub players: usize,
}

/// Things the music panel can ask the session to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MusicAction {
    PlayPause,
    Next,
    Prev,
    /// Seek to a fraction (0..=1) of the track.
    Seek(f32),
    /// Shows the next open player (#261).
    Switch,
}
