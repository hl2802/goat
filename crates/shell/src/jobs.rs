//! Work done away from the interface: files, network, pictures. Each job sends its result back.
use goat_core::agents::Agent;
use goat_core::color::Color;
use goat_core::date::{self, Date};
use goat_core::feeds::{self, Town, Weather};
use goat_core::hubs::{MediaSnapshot as HubMediaSnapshot, NotifySnapshot, ServiceHubs, SubscriberHub};
use goat_core::i18n::tr;
use goat_core::ics::{self, Event};
use goat_core::removal::Remove;
use goat_core::stash::{is_shot, Picture, StashKind};
use goat_core::usage::{self, Plan};
use goat_island::{
    AudioProvider, IslandProviders, MediaProvider, MediaSnapshot as IslandMediaSnapshot, MetricsProvider, MusicAction,
    NotifItem, NotifProvider, SharedMetricsSnapshot,
};
use goat_platform as os;
use goat_platform::image::Pixels;
use goat_platform::util::{data_dir, hwnd, thread, to_local};
use goat_platform::Post;
use std::any::Any;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Everything that arrives from other threads.
pub enum Msg {
    Key(os::keys::Key),
    Track(Option<os::media::Track>),
    Players(Vec<os::media::Player>),
    Levels([f32; os::audio::BANDS]),
    Sound(os::audio::Sound),
    Net(os::net::Net),
    Screens(Vec<os::power::Screen>),
    Schemes((Option<os::power::Mode>, Vec<os::power::Plan>)),
    InUse(os::privacy::InUse),
    Notes(os::notify::Event),
    Tray(os::tray::Event),
    Windows(os::wins::Change),
    Stats(os::stats::Stats, Option<Vec<os::stats::Process>>),
    Copied(Copied),
    /// The pointer moves with something dragged out of the stash.
    Dragged,
    /// It has been let go; `true` when somebody took it.
    Taken(bool),
    Icon(String, Option<Pixels>),
    /// The id and the name of an app that is gone, or what went wrong.
    Uninstalled(String, String, Result<(), String>),
    Apps(Vec<os::apps::App>),
    /// Installed apps changed on this computer.
    AppsChanged,
    /// What is pinned to the Windows taskbar.
    Pins(Vec<goat_core::tasks::Shortcut>),
    Name(String, String),
    Recent(Vec<(String, String)>),
    Files(String, Vec<os::files::Hit>),
    Weather(Option<Weather>),
    Towns(Vec<Town>),
    Events(Vec<Event>),
    Github(Vec<(Date, u8, u32)>),
    Limits(Vec<Plan>, Found),
    Release(crate::update::Answer),
    /// How much of the new version is here, 0–1.
    Fetched(f32),
    /// It is in place, or what went wrong.
    Updated(Result<(), String>),
    /// The threads of T3 Code, if they could be read.
    Agents(Option<Vec<Agent>>),
    /// A small picture of the desktop, its colour, and blurred ones for glass, by screen.
    Wallpaper(Pixels, Option<Color>, Vec<(isize, Pixels)>),
    Wallpapers(Vec<String>),
    ChosenIcon(String, String),
    /// Colour under the pointer while picking; `true` when it was clicked.
    Picked(Option<(Color, i32, i32, bool)>),
}

/// A way back to the interface's thread, which it wakes up.
#[derive(Clone)]
pub struct Link {
    tx: Sender<Msg>,
    host: isize,
    woken: Arc<AtomicBool>,
}
impl Link {
    pub fn new(host: isize) -> (Link, Receiver<Msg>) {
        let (tx, rx) = channel();
        (Link { tx, host, woken: Default::default() }, rx)
    }
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
        // One wake-up is enough for any number of messages.
        if !self.woken.swap(true, SeqCst) {
            unsafe {
                let _ = PostMessageW(Some(hwnd(self.host)), crate::win::WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }
    /// Call before reading the messages.
    pub fn awake(&self) {
        self.woken.store(false, SeqCst);
    }
    pub fn post<T: 'static>(&self, wrap: fn(T) -> Msg) -> Post<T> {
        let me = Mutex::new(self.clone());
        Arc::new(move |v| me.lock().unwrap().send(wrap(v)))
    }
}

/// Loads pictures. Windows takes some 35 ms for one icon of a store app, hence several threads.
pub struct Loader(Sender<(String, Option<isize>)>);
impl Loader {
    pub fn new(link: &Link) -> Loader {
        let (tx, rx) = channel::<(String, Option<isize>)>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..4 {
            let (rx, link) = (rx.clone(), link.clone());
            thread("pictures", move || loop {
                let Ok((key, window)) = rx.lock().unwrap().recv() else { return };
                let p = crate::icons::load(&key, window);
                link.send(Msg::Icon(key, p));
            });
        }
        Loader(tx)
    }
    pub fn load(&self, key: String, window: Option<isize>) {
        let _ = self.0.send((key, window));
    }
}

pub struct Copied {
    pub kind: StashKind,
    pub picture: Option<Picture>,
    /// A small version of a screenshot, to show at once.
    pub small: Option<Pixels>,
}

/// Pure capture gate: never reads when disabled, and discards captures whose
/// sync revision changed (paused/disabled) while reading the clipboard.
pub fn capture_if_active<T>(enabled: &impl Fn() -> bool, revision: &impl Fn() -> u64, read: impl FnOnce() -> Option<T>) -> Option<T> {
    if !enabled() {
        return None;
    }
    let rev = revision();
    let captured = read()?;
    if !enabled() || revision() != rev {
        return None;
    }
    Some(captured)
}

fn decode_clip_png(bytes: &[u8]) -> Option<Pixels> {
    os::image::decode_bounded(bytes, os::clipboard::MAX_PNG_DIM).ok()
}

/// Clipboard worker gated by shared `ClipboardSync` `enabled` and `revision` closures.
pub fn clips_gated(link: &Link, enabled: impl Fn() -> bool + Send + 'static, revision: impl Fn() -> u64 + Send + 'static) -> Sender<()> {
    let (tx, rx) = channel::<()>();
    let link = link.clone();
    thread("clipboard", move || {
        let mut sequence = 0;
        while rx.recv().is_ok() {
            // Of several in a row only the last is still there.
            while rx.try_recv().is_ok() {}
            if !enabled() {
                continue;
            }
            // What we copied ourselves is already where it belongs.
            if os::clipboard::owner() == link.host {
                continue;
            }
            let c = capture_if_active(&enabled, &revision, || {
                // Asked first: the program may be gone once its picture has been read.
                let from = os::clipboard::owner_program().unwrap_or_default();
                let plain = |kind| Some(Copied { kind, picture: None, small: None });
                os::clipboard::read_changed(0, &mut sequence).and_then(|c| match c {
                    os::clipboard::Clip::Text(t) => plain(StashKind::Text(t)),
                    os::clipboard::Clip::Files(f) => plain(StashKind::Files(f)),
                    os::clipboard::Clip::Image(p) => keep_picture(&p, None, &from),
                    os::clipboard::Clip::Png(b) => keep_picture(&decode_clip_png(&b)?, Some(&b), &from),
                })
            });
            if let Some(c) = c {
                link.send(Msg::Copied(c));
            }
        }
    });
    tx
}
/// The longer side of a picture that is looked at closely.
pub const BIG: u32 = 720;
/// Save a picture that was copied. It gets a name that says something wherever it is dragged to, in a
/// folder of its own.
fn keep_picture(p: &Pixels, png: Option<&[u8]>, from: &str) -> Option<Copied> {
    let shot = is_shot(from, os::keys::since_snip());
    let dir = data_dir().join("stash");
    // The same picture gets the same name, so copying it twice keeps it once.
    let sum = p.bgra.as_chunks::<8>().0.iter().fold(p.w as u64 * 31 + p.h as u64, |h, c| (h.rotate_left(5) ^ u64::from_le_bytes(*c)).wrapping_mul(0x517c_c1b7_2722_0a95));
    let own = dir.join(format!("{sum:016x}"));
    // Versions before 0.4 had no folders.
    let old = own.with_extension("png");
    let there = || std::fs::read_dir(&own).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "png"));
    let path = match Some(old).filter(|o| o.exists()).or_else(there) {
        Some(p) => p,
        None => {
            std::fs::create_dir_all(&own).ok()?;
            let what = if shot { tr("Screenshot") } else { tr("Picture") };
            let path = own.join(format!("{what} {}.png", date::stamp(os::util::local_now())));
            match png {
                Some(b) => goat_core::store::write_atomic(&path, b).ok()?,
                None => os::image::save_png(&path, p).ok()?,
            }
            path
        }
    };
    let k = (BIG as f32 / p.w.max(p.h) as f32).min(1.0);
    Some(Copied {
        picture: Some(Picture { w: p.w, h: p.h, bytes: path.metadata().map_or(0, |m| m.len()), shot }),
        small: shot.then(|| p.shrink((p.w as f32 * k) as u32, (p.h as f32 * k) as u32)),
        kind: StashKind::Image(path.to_string_lossy().into_owned()),
    })
}

pub use os::stats::StatsAsk;

/// Thread-safe handle wrapper for hub-backed background workers so senders can
/// dispatch commands without holding any lock across I/O or shutdown joins.
pub struct HubPort<H> {
    handle: Arc<Mutex<Option<H>>>,
}

impl<H> Clone for HubPort<H> {
    fn clone(&self) -> Self {
        Self { handle: Arc::clone(&self.handle) }
    }
}

impl<H> HubPort<H> {
    pub fn new(handle: H) -> Self {
        Self { handle: Arc::new(Mutex::new(Some(handle))) }
    }

    fn with<R>(&self, f: impl FnOnce(&H) -> R) -> Option<R> {
        let guard = self.handle.lock().unwrap_or_else(|e| e.into_inner());
        guard.as_ref().map(f)
    }

    pub fn take(&self) -> Option<H> {
        self.handle.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

impl HubPort<os::audio::AudioHubHandle> {
    pub fn send(&self, cmd: os::audio::Cmd) -> bool {
        self.with(|h| h.send(cmd)).unwrap_or(false)
    }
}

impl HubPort<os::media::MediaHubHandle> {
    pub fn send(&self, cmd: os::media::Cmd) -> bool {
        self.with(|h| h.send(cmd)).unwrap_or(false)
    }
}

impl HubPort<os::net::NetHubHandle> {
    pub fn send(&self, cmd: os::net::Cmd) -> bool {
        self.with(|h| h.send(cmd)).unwrap_or(false)
    }
}

impl HubPort<os::notify::NotifyHubHandle> {
    pub fn send(&self, cmd: os::notify::Cmd) -> bool {
        self.with(|h| h.send(cmd)).unwrap_or(false)
    }
}

impl HubPort<os::stats::StatsHubHandle> {
    pub fn send(&self, ask: StatsAsk) -> bool {
        self.with(|h| h.request(ask)).unwrap_or(false)
    }
}

pub fn notify_hub(hubs: &ServiceHubs, link: &Link) -> HubPort<os::notify::NotifyHubHandle> {
    HubPort::new(os::notify::start_with_hub((*hubs.notify).clone(), Some(link.post(Msg::Notes))))
}

pub fn media_hub(hubs: &ServiceHubs, link: &Link) -> HubPort<os::media::MediaHubHandle> {
    HubPort::new(os::media::start_with_hub((*hubs.media).clone(), Some(link.post(Msg::Track)), Some(link.post(Msg::Players))))
}

pub fn audio_hub(hubs: &ServiceHubs, link: &Link) -> HubPort<os::audio::AudioHubHandle> {
    HubPort::new(os::audio::start_with_hub((*hubs.audio).clone(), Some(link.post(Msg::Sound))))
}

pub fn listen_hub(hubs: &ServiceHubs, link: &Link, app: String) -> os::audio::AudioLevelsHandle {
    os::audio::listen_with_hub(app, (*hubs.audio).clone(), Some(link.post(Msg::Levels)))
}

pub fn net_hub(hubs: &ServiceHubs, link: &Link) -> HubPort<os::net::NetHubHandle> {
    HubPort::new(os::net::start_with_hub((*hubs.power_net).clone(), Some(link.post(Msg::Net))))
}

pub fn stats_hub(hubs: &ServiceHubs, link: &Link) -> HubPort<os::stats::StatsHubHandle> {
    HubPort::new(os::stats::start_with_hub((*hubs.metrics).clone(), Duration::from_millis(1000), Some(link.post(|(s, p)| Msg::Stats(s, p)))))
}

struct HubListenerToken<T: Clone + Send + Sync + 'static> {
    hub: Arc<SubscriberHub<T>>,
    id: u64,
}

impl<T: Clone + Send + Sync + 'static> Drop for HubListenerToken<T> {
    fn drop(&mut self) {
        self.hub.remove_listener(self.id);
    }
}

fn map_notif_items(snap: &NotifySnapshot) -> Vec<NotifItem> {
    snap.items
        .iter()
        .map(|n| NotifItem {
            id: n.id,
            aumid: n.aumid.clone(),
            app: n.app.clone(),
            title: n.title.clone(),
            body: n.body.clone(),
            at_ms: n.at_unix_ms,
        })
        .collect()
}

fn now_unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn map_media_snapshot(src: &HubMediaSnapshot, unix_now_ms: u64, tick_now_ms: u64) -> Option<IslandMediaSnapshot> {
    if src.title.is_empty() && src.app_id.is_empty() && !src.playing {
        return None;
    }
    let age_ms = if src.updated_at_ms > 0 { unix_now_ms.saturating_sub(src.updated_at_ms) } else { 0 };
    Some(IslandMediaSnapshot {
        app_id: src.app_id.clone(),
        title: src.title.clone(),
        artist: src.artist.clone(),
        album: src.album.clone(),
        playing: src.playing,
        position_ms: src.position_ms,
        duration_ms: src.duration_ms,
        updated_at_ms: tick_now_ms.saturating_sub(age_ms),
        rate: src.rate,
        art: src.art.clone(),
        no_seek: !src.can_seek,
        player: src.player_index,
        players: src.sources,
    })
}

fn map_metrics_snapshot(src: &goat_core::hubs::MetricsSnapshot) -> SharedMetricsSnapshot {
    SharedMetricsSnapshot {
        cpu_pct: src.cpu_pct,
        mem_used_bytes: src.ram_used_bytes,
        mem_total_bytes: src.ram_total_bytes,
        gpu_pct: src.gpu_pct,
        gpu_temp_c: src.gpu_temp_c,
        npu_pct: src.npu_pct,
        disk_bps: src.disk_bps,
        net_bps: (src.net_rx_bps + src.net_tx_bps).max(0.0) as u64,
    }
}

#[allow(non_snake_case)]
mod quiet_hours {
    use windows::core::*;
    use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
    use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};

    const CLSID_QUIET_HOURS_SETTINGS: GUID = GUID::from_u128(0xf53321fa_34f8_4b7f_b9a3_361877cb94cf);

    #[interface("6bff4732-81ec-4ffb-ae67-b6c1bc29631f")]
    unsafe trait IQuietHoursSettings: IUnknown {
        fn get_UserSelectedProfile(&self, profile: *mut PWSTR) -> HRESULT;
        fn put_UserSelectedProfile(&self, profile: PCWSTR) -> HRESULT;
    }

    struct ComInit(bool);
    impl Drop for ComInit {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    pub fn set(on: bool) -> Result<()> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let _com = ComInit(hr.is_ok());
        if hr.is_err() && hr != RPC_E_CHANGED_MODE {
            return Err(hr.into());
        }
        let profile = if on { w!("Microsoft.QuietHoursProfile.PriorityOnly") } else { w!("Microsoft.QuietHoursProfile.Unrestricted") };
        unsafe {
            let settings: IQuietHoursSettings = CoCreateInstance(&CLSID_QUIET_HOURS_SETTINGS, None, CLSCTX_LOCAL_SERVER)?;
            settings.put_UserSelectedProfile(profile).ok()
        }
    }
}

struct ShellNotifProvider {
    hubs: Arc<ServiceHubs>,
    port: HubPort<os::notify::NotifyHubHandle>,
}

impl NotifProvider for ShellNotifProvider {
    fn subscribe(&self) -> Box<dyn Any + Send + Sync> {
        Box::new(self.hubs.notify.subscribe())
    }

    fn on_update(&self, cb: Arc<dyn Fn(Vec<NotifItem>) + Send + Sync>) -> Option<Box<dyn Any + Send + Sync>> {
        let id = self.hubs.notify.on_update(Arc::new(move |snap, _| cb(map_notif_items(snap))))?;
        Some(Box::new(HubListenerToken { hub: Arc::clone(&self.hubs.notify), id }))
    }

    fn access_granted(&self) -> Option<bool> {
        self.hubs.notify.snapshot().and_then(|s| s.access_granted)
    }

    fn snapshot(&self) -> Option<Vec<NotifItem>> {
        self.hubs.notify.snapshot().map(|s| map_notif_items(&s))
    }

    fn dismiss(&self, id: u32) {
        let _ = self.port.send(os::notify::Cmd::Remove(id));
    }

    fn dismiss_all(&self, ids: Vec<u32>) {
        if !ids.is_empty() || self.hubs.notify.snapshot().is_some_and(|s| !s.items.is_empty()) {
            let _ = self.port.send(os::notify::Cmd::Clear);
        }
    }

    fn set_dnd(&self, on: bool) {
        thread("dnd-toggle", move || {
            let _ = quiet_hours::set(on);
        });
    }
}

struct ShellMediaProvider {
    hubs: Arc<ServiceHubs>,
    port: HubPort<os::media::MediaHubHandle>,
}

impl MediaProvider for ShellMediaProvider {
    fn subscribe(&self) -> Box<dyn Any + Send + Sync> {
        Box::new(self.hubs.media.subscribe())
    }

    fn on_update(&self, cb: Arc<dyn Fn(Option<IslandMediaSnapshot>) + Send + Sync>) -> Option<Box<dyn Any + Send + Sync>> {
        let id = self.hubs.media.on_update(Arc::new(move |snap, _| {
            let tick = unsafe { GetTickCount64() };
            cb(map_media_snapshot(snap, now_unix_ms(), tick));
        }))?;
        Some(Box::new(HubListenerToken { hub: Arc::clone(&self.hubs.media), id }))
    }

    fn snapshot(&self) -> Option<IslandMediaSnapshot> {
        let tick = unsafe { GetTickCount64() };
        self.hubs.media.snapshot().and_then(|s| map_media_snapshot(&s, now_unix_ms(), tick))
    }

    fn act(&self, action: MusicAction) {
        let cmd = match action {
            MusicAction::PlayPause => os::media::Cmd::Toggle,
            MusicAction::Next => os::media::Cmd::Next,
            MusicAction::Prev => os::media::Cmd::Prev,
            MusicAction::Switch => os::media::Cmd::Other,
            MusicAction::Seek(frac) => {
                let dur_ms = self.hubs.media.snapshot().map_or(0, |s| s.duration_ms);
                os::media::Cmd::Seek(f64::from(frac.clamp(0.0, 1.0)) * (dur_ms as f64 / 1000.0))
            }
        };
        let _ = self.port.send(cmd);
    }

    fn set_player(&self, _player: &str) {}
}

struct ShellAudioProvider {
    hubs: Arc<ServiceHubs>,
    port: HubPort<os::audio::AudioHubHandle>,
}

impl AudioProvider for ShellAudioProvider {
    fn subscribe(&self) -> Box<dyn Any + Send + Sync> {
        Box::new(self.hubs.audio.subscribe())
    }

    fn master_volume(&self) -> Option<(f32, bool)> {
        self.hubs.audio.snapshot().map(|s| (s.master_volume, s.master_muted))
    }

    fn set_master_volume(&self, level: f32) -> Result<(), String> {
        if self.port.send(os::audio::Cmd::Volume(level.clamp(0.0, 1.0))) {
            Ok(())
        } else {
            Err("audio service unavailable".into())
        }
    }

    fn set_master_mute(&self, muted: bool) -> Result<(), String> {
        if self.hubs.audio.snapshot().is_some_and(|s| s.master_muted == muted) {
            return Ok(());
        }
        if self.port.send(os::audio::Cmd::ToggleMute) {
            Ok(())
        } else {
            Err("audio service unavailable".into())
        }
    }

    fn set_app_volume(&self, exe: &str, level: f32) -> Result<(), String> {
        if self.port.send(os::audio::Cmd::Session(exe.to_string(), level.clamp(0.0, 1.0))) {
            Ok(())
        } else {
            Err("audio service unavailable".into())
        }
    }

    fn set_app_mute(&self, exe: &str, muted: bool) -> Result<(), String> {
        if self.port.send(os::audio::Cmd::SessionMute(exe.to_string(), muted)) {
            Ok(())
        } else {
            Err("audio service unavailable".into())
        }
    }
}

struct ShellMetricsProvider {
    hubs: Arc<ServiceHubs>,
}

impl MetricsProvider for ShellMetricsProvider {
    fn subscribe(&self) -> Box<dyn Any + Send + Sync> {
        Box::new(self.hubs.metrics.subscribe())
    }

    fn snapshot(&self) -> Option<SharedMetricsSnapshot> {
        self.hubs.metrics.snapshot().map(|s| map_metrics_snapshot(&s))
    }
}

pub fn island_providers(
    hubs: &Arc<ServiceHubs>,
    notes: &HubPort<os::notify::NotifyHubHandle>,
    media: &HubPort<os::media::MediaHubHandle>,
    audio: &HubPort<os::audio::AudioHubHandle>,
) -> IslandProviders {
    IslandProviders {
        notif: Some(Arc::new(ShellNotifProvider { hubs: Arc::clone(hubs), port: notes.clone() })),
        media: Some(Arc::new(ShellMediaProvider { hubs: Arc::clone(hubs), port: media.clone() })),
        audio: Some(Arc::new(ShellAudioProvider { hubs: Arc::clone(hubs), port: audio.clone() })),
        metrics: Some(Arc::new(ShellMetricsProvider { hubs: Arc::clone(hubs) })),
    }
}

static APPS: AtomicU64 = AtomicU64::new(0);
pub fn apps(link: &Link) {
    let link = link.clone();
    let turn = APPS.fetch_add(1, SeqCst) + 1;
    thread("apps", move || {
        // Quick to read, so the bar does not wait for the list of apps to have its pins.
        link.send(Msg::Pins(os::apps::taskbar_pins()));
        let mut v = os::apps::installed();
        for g in os::apps::steam() {
            // Keep the Start shortcut and let the manifest supply the game folder.
            if let Some(a) = v.iter_mut().find(|a| goat_core::tasks::same_steam_game(&a.id, &a.name, &g.id, &g.name)) {
                if a.id == g.id && a.place.is_empty() {
                    a.place = g.place;
                }
            } else {
                v.push(g);
            }
        }
        v.sort_by_key(|a| a.name.chars().flat_map(|c| goat_core::search::fold(c).to_lowercase()).collect::<String>());
        // A newer scan has started in the meantime.
        if APPS.load(SeqCst) == turn {
            link.send(Msg::Apps(v));
        }
    });
}
/// Remove an app, and tell when it is gone. An uninstaller asks questions and starts others to do the
/// work, so what counts is the list of Windows. After ten minutes nobody waits any more.
pub fn uninstall(link: &Link, a: os::apps::App) {
    let link = link.clone();
    thread("uninstall", move || {
        let there = || match &a.remove {
            Remove::Entry(e) => os::apps::listed(e),
            Remove::Steam(_) => os::apps::steam().iter().any(|g| g.id == a.id),
            _ => false,
        };
        let done = match os::apps::uninstall(&a.remove) {
            Ok(false) => return,
            Ok(true) => {
                let mut turns = 0;
                while there() {
                    turns += 1;
                    if turns > 300 {
                        return;
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
                Ok(())
            }
            Err(e) => Err(e),
        };
        link.send(Msg::Uninstalled(a.id, a.name, done));
    });
}
pub fn describe(link: &Link, exe: String) {
    let link = link.clone();
    thread("name", move || {
        let name = os::wins::describe(&exe);
        link.send(Msg::Name(exe, name));
    });
}
pub fn recent(link: &Link) {
    let link = link.clone();
    thread("recent", move || link.send(Msg::Recent(os::apps::recent(6))));
}
pub fn wallpapers(link: &Link) {
    let link = link.clone();
    thread("wallpapers", move || link.send(Msg::Wallpapers(os::wallpaper::choices(60))));
}

static QUERY: AtomicU64 = AtomicU64::new(0);
pub fn files(link: &Link, query: String) {
    let link = link.clone();
    let turn = QUERY.fetch_add(1, SeqCst) + 1;
    thread("files", move || {
        const MAX: usize = 8;
        // Something else may be typed in the meantime.
        let current = || QUERY.load(SeqCst) == turn;
        let mut hits = os::files::search(&query, MAX).unwrap_or_default();
        if current() {
            link.send(Msg::Files(query.clone(), hits.clone()));
        }
        if hits.len() < MAX && current() {
            let more = os::files::elsewhere(&query, MAX - hits.len());
            if !more.is_empty() && current() {
                hits.extend(more);
                link.send(Msg::Files(query, hits));
            }
        }
    });
}

pub fn weather(link: &Link, t: &Town) {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.3}&longitude={:.3}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code,is_day&hourly=temperature_2m,weather_code,precipitation_probability&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=7",
        t.lat, t.lon
    );
    let link = link.clone();
    thread("weather", move || link.send(Msg::Weather(os::web::get(&url).ok().and_then(|j| feeds::weather(&j)))));
}
pub fn towns(link: &Link, name: &str) {
    // It knows `zh`, but not `zh-tw`.
    let lang = goat_core::i18n::language_code().split('-').next().unwrap_or("en");
    let url = format!("https://geocoding-api.open-meteo.com/v1/search?count=6&language={lang}&name={}", goat_core::search::encode(name));
    let link = link.clone();
    thread("towns", move || link.send(Msg::Towns(os::web::get(&url).map(|j| feeds::towns(&j)).unwrap_or_default())));
}
/// Calendars from last year to next year; a calendar that cannot be fetched keeps its last copy.
pub fn calendars(link: &Link, urls: Vec<String>) {
    let link = link.clone();
    thread("calendars", move || {
        let today = Date::of(os::util::local_now());
        let dir = data_dir().join("calendars");
        let _ = std::fs::create_dir_all(&dir);
        let mut all = vec![];
        for u in &urls {
            let copy = dir.join(format!("{:016x}.ics", hash(u)));
            let text = match os::web::get(u) {
                Ok(t) if t.contains("BEGIN:VCALENDAR") => {
                    let _ = goat_core::store::write_atomic(&copy, t.as_bytes());
                    t
                }
                _ => std::fs::read_to_string(&copy).unwrap_or_default(),
            };
            all.extend(ics::events(&text, today.add(-60), today.add(370), &to_local));
        }
        all.sort_by_key(|e| e.start);
        link.send(Msg::Events(all));
    });
}
fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}
pub fn github(link: &Link, user: &str) {
    if user.is_empty() || !user.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return;
    }
    let url = format!("https://github.com/users/{user}/contributions");
    let link = link.clone();
    thread("github", move || {
        if let Ok(t) = os::web::get(&url) {
            link.send(Msg::Github(feeds::contributions(&t)));
        }
    });
}

/// Where the status line command leaves what Claude Code told it.
pub fn claude_file() -> PathBuf {
    data_dir().join("claude.json")
}
fn age(p: &std::path::Path) -> Option<i64> {
    Some(p.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64)
}
/// What the search for limits came upon.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// A change to local sign-in state can mean a different account.
    pub codex_since: Option<i64>,
    /// Accounts T3 Code knows; `None` when it is not on this PC.
    pub t3: Option<usize>,
    /// The Claude app writes its limits down here.
    pub claude: bool,
    /// Accounts in each source of one's own.
    pub own: Vec<usize>,
}

/// Where T3 Code keeps the state of its providers, one file for each.
fn t3_files() -> Option<Vec<PathBuf>> {
    let dir = std::fs::read_dir(os::agents::root()?.join("caches")).ok()?;
    let mut v: Vec<_> = dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    v.sort();
    Some(v)
}
pub fn agents(link: &Link) {
    let link = link.clone();
    thread("agents", move || {
        let rows = os::agents::root().and_then(|r| os::agents::read(&r));
        link.send(Msg::Agents(rows.map(|r| goat_core::agents::agents(&r))));
    });
}
/// Collects AI usage limits strictly gated on opt-in flags (`cfg.t3`, `cfg.claude`, `cfg.codex`)
/// so disabled providers never touch disk or external caches.
fn collect_limits_with(
    cfg: &goat_core::config::Ai,
    read_claude_cli: impl FnOnce() -> Option<Plan>,
    read_claude_app: impl FnOnce() -> (bool, Option<Plan>),
    read_codex: impl FnOnce() -> (Option<i64>, Option<Plan>),
    read_t3: impl FnOnce() -> Option<Vec<Plan>>,
    mut read_source: impl FnMut(&str) -> Vec<Plan>,
) -> (Vec<Plan>, Found) {
    let mut all = vec![];
    let claude = if cfg.claude {
        all.extend(read_claude_cli());
        let (found_app, app_plan) = read_claude_app();
        all.extend(app_plan);
        found_app
    } else {
        false
    };
    let codex_since = if cfg.codex {
        let (since, plan) = read_codex();
        all.extend(plan);
        since
    } else {
        None
    };
    let t3_count = if cfg.t3 {
        read_t3().map(|mut t3| {
            // It reads all accounts together, so one that stayed behind was removed there.
            let newest = t3.iter().map(|p| p.seen).max().unwrap_or(0);
            t3.retain(|p| p.seen > newest - 86400);
            let n = t3.len();
            all.extend(t3);
            n
        })
    } else {
        None
    };
    let mut found = Found { codex_since, t3: t3_count, claude, own: vec![] };
    for s in &cfg.sources {
        let own = read_source(s);
        found.own.push(own.len());
        all.extend(own);
    }
    all = usage::merge(all);
    // Claude and Codex first, accounts of one service together.
    let maker: Vec<String> = all.iter().map(|p| p.maker.clone()).collect();
    all.sort_by_key(|p| match p.id.as_str() {
        "claude" => 0,
        "codex" => 1,
        _ => 2 + maker.iter().position(|m| *m == p.maker).unwrap_or(0),
    });
    (all, found)
}

/// Reads the limits the tools left on this computer, and whatever else the settings name.
pub fn limits(link: &Link, cfg: &goat_core::config::Ai) {
    let (link, cfg) = (link.clone(), cfg.clone());
    thread("limits", move || {
        let home = cfg.codex.then(codex_home).flatten();
        let (all, found) = collect_limits_with(
            &cfg,
            || {
                let f = claude_file();
                std::fs::read_to_string(&f).ok().and_then(|t| usage::claude(&t, age(&f)?))
            },
            || {
                let app = claude_app_file();
                (app.is_some(), app.and_then(claude_app))
            },
            || {
                let codex_since = home.as_ref().and_then(|p| age(&p.join("auth.json")));
                let plan = home.as_ref().and_then(|h| codex(h.join("sessions"), codex_since));
                (codex_since, plan)
            },
            || {
                let files = t3_files()?;
                Some(files.iter().filter_map(|f| usage::t3(&std::fs::read_to_string(f).ok()?)).collect())
            },
            |s| match s.starts_with("https://") {
                true => usage::own(&fetched(s), s, os::util::now()),
                false => std::fs::read_to_string(s).map(|t| usage::own(&t, s, age(s.as_ref()).unwrap_or(0))).unwrap_or_default(),
            },
        );
        // A slow custom source may have kept this worker alive across an account switch.
        if home.as_ref().and_then(|p| age(&p.join("auth.json"))) == found.codex_since {
            link.send(Msg::Limits(all, found));
        }
    });
}
/// A page, asked for at most every five minutes, dropping the cache lock before any network I/O.
fn fetched(url: &str) -> String {
    static KEPT: Mutex<Vec<(String, Instant, String)>> = Mutex::new(vec![]);
    fetched_with(&KEPT, url, 290, |u| os::web::get(u).unwrap_or_default())
}

fn fetched_with(
    cache: &Mutex<Vec<(String, Instant, String)>>,
    url: &str,
    max_age_secs: u64,
    fetch: impl FnOnce(&str) -> String,
) -> String {
    {
        let kept = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(k) = kept.iter().find(|k| k.0 == url && k.1.elapsed().as_secs() < max_age_secs) {
            return k.2.clone();
        }
    }
    let text = fetch(url);
    {
        let mut kept = cache.lock().unwrap_or_else(|e| e.into_inner());
        kept.retain(|k| k.0 != url && k.1.elapsed().as_secs() < max_age_secs);
        if kept.len() >= 32 {
            kept.remove(0);
        }
        kept.push((url.into(), Instant::now(), text.clone()));
    }
    text
}
type Dated = (std::time::SystemTime, PathBuf);
/// In the folder of the Claude app: there is one for each edition of it.
fn claude_app_file() -> Option<Dated> {
    const NAME: &str = "plan-usage-history.json";
    let dir = |v: &str| std::env::var_os(v).map(PathBuf::from);
    let editions = std::fs::read_dir(dir("LOCALAPPDATA")?.join("Claude-Data")).into_iter().flatten().flatten().map(|e| e.path());
    let files = editions.chain(dir("APPDATA").map(|d| d.join("Claude"))).map(|d| d.join(NAME));
    files.filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f))).max_by_key(|f| f.0)
}
fn claude_app(f: Dated) -> Option<Plan> {
    // It is written a few times an hour and looked at more often; never hold the mutex across disk I/O.
    static KEPT: Mutex<Option<(Dated, String)>> = Mutex::new(None);
    let cached = {
        let kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        kept.as_ref().filter(|k| k.0 == f).map(|k| k.1.clone())
    };
    let text = match cached {
        Some(t) => t,
        None => {
            let text = std::fs::read_to_string(&f.1).ok()?;
            let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
            *kept = Some((f, text.clone()));
            text
        }
    };
    usage::claude_app(&text, os::util::now())
}
fn codex_home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME").filter(|p| !p.is_empty()).map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".codex")))
}
fn codex(root: PathBuf, since: Option<i64>) -> Option<Plan> {
    use std::io::{Read, Seek, SeekFrom};
    // Year, month, day: the newest folders are the last ones by name.
    let newest = |p: &PathBuf| {
        let mut v: Vec<PathBuf> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
        v.sort();
        v.reverse();
        v
    };
    let days = newest(&root).into_iter().take(2).flat_map(|y| newest(&y).into_iter().take(2)).flat_map(|m| newest(&m).into_iter().take(4));
    let mut files: Vec<_> = days.take(6).flat_map(|d| newest(&d)).filter_map(|f| Some((age(&f)?, f))).collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files.truncate(5);
    usage::newest_codex(&files, since, |f| {
        // The limits are repeated all the time, so the end of the file is enough.
        let mut f = std::fs::File::open(f).ok()?;
        let len = f.metadata().ok()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(512 << 10))).ok()?;
        let mut b = vec![];
        f.read_to_end(&mut b).ok()?;
        Some(b)
    })
}

/// `screens`: the ones that need a blurred picture, as id, x, y, width, height.
pub fn wallpaper(link: &Link, main: (i32, i32), screens: Vec<(isize, i32, i32, i32, i32)>) {
    let link = link.clone();
    thread("wallpaper", move || {
        let small = os::wallpaper::pixels(&os::wallpaper::current(main.0, main.1), 320, 180);
        let accent = goat_core::color::accent(&small.rgba());
        let blurred = screens
            .into_iter()
            .map(|(id, x, y, w, h)| {
                let mut p = os::wallpaper::pixels(&os::wallpaper::current(x + w / 2, y + h / 2), (w / 8).max(1) as u32, (h / 8).max(1) as u32);
                p.blur(9);
                (id, p)
            })
            .collect();
        link.send(Msg::Wallpaper(small, accent, blurred));
    });
}

/// Let the user choose a picture for an app.
pub fn choose_icon(link: &Link, id: String) {
    let link = link.clone();
    thread("icon", move || {
        if let Some(p) = crate::pick::file() {
            link.send(Msg::ChosenIcon(id, p));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn fetched_drops_cache_lock_before_io_and_caches_responses() {
        let cache = Mutex::new(vec![]);
        let calls = AtomicUsize::new(0);
        let first = fetched_with(&cache, "https://example.com/usage.json", 290, |url| {
            calls.fetch_add(1, SeqCst);
            // Must be able to acquire the cache mutex while network I/O is running.
            assert!(cache.try_lock().is_ok(), "mutex must not be held across I/O");
            format!("ok:{url}")
        });
        assert_eq!(first, "ok:https://example.com/usage.json");
        assert_eq!(calls.load(SeqCst), 1);

        let second = fetched_with(&cache, "https://example.com/usage.json", 290, |_| {
            calls.fetch_add(1, SeqCst);
            "unexpected".into()
        });
        assert_eq!(second, "ok:https://example.com/usage.json");
        assert_eq!(calls.load(SeqCst), 1);
    }

    #[test]
    fn limits_never_touches_disabled_ai_sources() {
        let cfg = goat_core::config::Ai { t3: false, claude: false, codex: false, ..Default::default() };
        let t3_called = AtomicBool::new(false);
        let claude_cli_called = AtomicBool::new(false);
        let claude_app_called = AtomicBool::new(false);
        let codex_called = AtomicBool::new(false);

        let (plans, found) = collect_limits_with(
            &cfg,
            || {
                claude_cli_called.store(true, SeqCst);
                None
            },
            || {
                claude_app_called.store(true, SeqCst);
                (true, None)
            },
            || {
                codex_called.store(true, SeqCst);
                (Some(123), None)
            },
            || {
                t3_called.store(true, SeqCst);
                Some(vec![])
            },
            |_| vec![],
        );

        assert!(plans.is_empty());
        assert_eq!(found, Found { codex_since: None, t3: None, claude: false, own: vec![] });
        assert!(!t3_called.load(SeqCst));
        assert!(!claude_cli_called.load(SeqCst));
        assert!(!claude_app_called.load(SeqCst));
        assert!(!codex_called.load(SeqCst));
    }

    #[test]
    fn clips_gate_drops_disabled_or_revision_changed_captures() {
        let enabled = AtomicBool::new(false);
        let rev = AtomicU64::new(1);
        let read_called = AtomicBool::new(false);

        let disabled = capture_if_active(
            &|| enabled.load(SeqCst),
            &|| rev.load(SeqCst),
            || {
                read_called.store(true, SeqCst);
                Some("secret")
            },
        );
        assert_eq!(disabled, None);
        assert!(!read_called.load(SeqCst));

        enabled.store(true, SeqCst);
        let stale = capture_if_active(
            &|| enabled.load(SeqCst),
            &|| rev.load(SeqCst),
            || {
                rev.fetch_add(1, SeqCst);
                Some("stale")
            },
        );
        assert_eq!(stale, None);

        let ok = capture_if_active(&|| enabled.load(SeqCst), &|| rev.load(SeqCst), || Some("fresh"));
        assert_eq!(ok, Some("fresh"));
    }

    #[test]
    fn service_hubs_notif_provider_bridges_subscribers_snapshots_and_dismiss() {
        let hubs = ServiceHubs::shared();
        // Test pure-Rust bridge via ServiceHubs without spawning WinRT threads.
        let notif_hub = Arc::clone(&hubs.notify);
        let provider = ShellNotifProvider {
            hubs: Arc::clone(&hubs),
            port: HubPort { handle: Arc::new(Mutex::new(None)) },
        };
        assert_eq!(notif_hub.subscriber_count(), 0);
        let sub = provider.subscribe();
        assert_eq!(notif_hub.subscriber_count(), 1);

        let seen = Arc::new(Mutex::new(Vec::<Vec<NotifItem>>::new()));
        let seen_cb = Arc::clone(&seen);
        let hook = provider.on_update(Arc::new(move |items| {
            seen_cb.lock().unwrap().push(items);
        }));
        assert!(hook.is_some());

        notif_hub.publish(NotifySnapshot {
            access_granted: Some(true),
            unread_count: 1,
            items: vec![goat_core::hubs::NotifySummary::bounded(7, "Mail", "mail.aumid", "Hi", "Body", 123_000, false)],
            ..Default::default()
        });
        assert_eq!(provider.access_granted(), Some(true));
        let snap = provider.snapshot().expect("snapshot");
        assert_eq!(snap.len(), 1);
        assert_eq!(snap[0].id, 7);
        assert_eq!(snap[0].title, "Hi");
        assert_eq!(seen.lock().unwrap().len(), 1);

        drop(hook);
        notif_hub.publish(NotifySnapshot::default());
        assert_eq!(seen.lock().unwrap().len(), 1, "unregistered hook must not receive updates");

        drop(sub);
        assert_eq!(notif_hub.subscriber_count(), 0);
    }

    #[test]
    fn service_hubs_media_provider_bridges_timestamps_empty_state_and_subscribers() {
        let hubs = ServiceHubs::shared();
        let provider = ShellMediaProvider {
            hubs: Arc::clone(&hubs),
            port: HubPort { handle: Arc::new(Mutex::new(None)) },
        };
        assert_eq!(hubs.media.subscriber_count(), 0);
        let sub = provider.subscribe();
        assert_eq!(hubs.media.subscriber_count(), 1);

        let seen = Arc::new(Mutex::new(Vec::<Option<IslandMediaSnapshot>>::new()));
        let seen_cb = Arc::clone(&seen);
        let hook = provider.on_update(Arc::new(move |snap| {
            seen_cb.lock().unwrap().push(snap);
        }));

        // Empty snapshot maps to None.
        assert!(map_media_snapshot(&HubMediaSnapshot::default(), 10_000, 5_000).is_none());

        let now_unix = now_unix_ms();
        hubs.media.publish(HubMediaSnapshot {
            app_id: "Spotify.exe".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            playing: true,
            can_seek: true,
            position_ms: 4_000,
            duration_ms: 120_000,
            updated_at_ms: now_unix.saturating_sub(250),
            rate: 1.0,
            sources: 2,
            player_index: 1,
            ..Default::default()
        });
        let snap = provider.snapshot().expect("media snapshot");
        assert_eq!(snap.title, "Song");
        assert!(!snap.no_seek);
        assert_eq!(snap.player, 1);
        assert_eq!(snap.players, 2);
        assert_eq!(seen.lock().unwrap().len(), 1);

        let mapped_tick = map_media_snapshot(
            &HubMediaSnapshot { title: "T".into(), updated_at_ms: 9_700, ..Default::default() },
            10_000,
            5_000,
        )
        .unwrap();
        assert_eq!(mapped_tick.updated_at_ms, 4_700);

        drop(hook);
        drop(sub);
        assert_eq!(hubs.media.subscriber_count(), 0);
    }

    #[test]
    fn service_hubs_audio_metrics_and_cancel_all_work_cleanly() {
        let hubs = ServiceHubs::shared();
        let audio = ShellAudioProvider {
            hubs: Arc::clone(&hubs),
            port: HubPort { handle: Arc::new(Mutex::new(None)) },
        };
        let metrics = ShellMetricsProvider { hubs: Arc::clone(&hubs) };

        let a_sub = audio.subscribe();
        let m_sub = metrics.subscribe();
        assert!(hubs.audio.is_active());
        assert!(hubs.metrics.is_active());

        hubs.audio.publish(goat_core::hubs::AudioSnapshot {
            master_volume: 0.65,
            master_muted: true,
            ..Default::default()
        });
        assert_eq!(audio.master_volume(), Some((0.65, true)));
        // Same mute state is an immediate no-op Ok(()).
        assert!(audio.set_master_mute(true).is_ok());

        hubs.metrics.publish(goat_core::hubs::MetricsSnapshot {
            cpu_pct: 25.0,
            ram_used_bytes: 1024,
            ram_total_bytes: 4096,
            disk_bps: 500,
            net_rx_bps: 300.0,
            net_tx_bps: 200.0,
            ..Default::default()
        });
        let m = metrics.snapshot().expect("metrics snapshot");
        assert_eq!(m.cpu_pct, 25.0);
        assert_eq!(m.net_bps, 500);

        hubs.cancel_all();
        assert!(hubs.audio.is_cancelled());
        assert!(hubs.metrics.is_cancelled());
        assert!(hubs.media.is_cancelled());
        assert!(hubs.notify.is_cancelled());
        assert!(hubs.power_net.is_cancelled());

        drop((a_sub, m_sub));
        assert_eq!(hubs.audio.subscriber_count(), 0);
        assert_eq!(hubs.metrics.subscriber_count(), 0);
    }

    #[test]
    fn decode_clip_png_rejects_oversized_png_dimensions_before_allocation() {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        fn png_crc32(data: &[u8]) -> u32 {
            let mut crc = 0xffff_ffffu32;
            for &b in data {
                crc ^= u32::from(b);
                for _ in 0..8 {
                    let mask = (crc & 1).wrapping_neg();
                    crc = (crc >> 1) ^ (0xedb8_8320 & mask);
                }
            }
            !crc
        }
        fn push_chunk(out: &mut Vec<u8>, tag: &[u8; 4], payload: &[u8]) {
            out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
            let crc_start = out.len();
            out.extend_from_slice(tag);
            out.extend_from_slice(payload);
            let crc = png_crc32(&out[crc_start..]);
            out.extend_from_slice(&crc.to_be_bytes());
        }

        // Small PNG payload declaring 20000 x 20000 in IHDR (would allocate ~1.6 GiB if unbounded).
        let mut ihdr = [0u8; 13];
        ihdr[0..4].copy_from_slice(&20_000u32.to_be_bytes());
        ihdr[4..8].copy_from_slice(&20_000u32.to_be_bytes());
        ihdr[8] = 8; // bit depth
        ihdr[9] = 6; // RGBA
        let mut oversized_png = Vec::from(&b"\x89PNG\r\n\x1a\n"[..]);
        push_chunk(&mut oversized_png, b"IHDR", &ihdr);
        push_chunk(&mut oversized_png, b"IEND", &[]);

        assert!(os::image::decode_bounded(&oversized_png, os::clipboard::MAX_PNG_DIM).is_err());
        assert!(decode_clip_png(&oversized_png).is_none());
    }
}
