//! What is playing, from whichever app plays it.
use crate::image::{self, Pixels};
use crate::Post;
use goat_core::hubs::{MediaSnapshot, SubscriberHub};
use std::sync::mpsc::{channel, sync_channel, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::*;
use windows::Storage::Streams::*;

type Session = GlobalSystemMediaTransportControlsSession;
type Manager = GlobalSystemMediaTransportControlsSessionManager;

#[derive(Clone, Debug)]
pub struct Track {
    pub app: String,
    pub title: String,
    pub artist: String,
    pub cover: Option<Arc<Pixels>>,
    pub playing: bool,
    /// Seconds at the moment `at`.
    pub position: f64,
    pub duration: f64,
    pub at: Instant,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_seek: bool,
    /// How many apps offer something to play.
    pub sources: usize,
}
impl Track {
    pub fn now(&self) -> f64 {
        let p = self.position + if self.playing { self.at.elapsed().as_secs_f64() } else { 0.0 };
        if self.duration > 0.0 {
            p.min(self.duration)
        } else {
            p
        }
    }
}
impl PartialEq for Track {
    fn eq(&self, o: &Self) -> bool {
        let same_cover = match (&self.cover, &o.cover) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        same_cover
            && (&self.app, &self.title, &self.artist, self.playing, self.duration, self.can_next, self.can_prev, self.can_seek, self.sources)
                == (&o.app, &o.title, &o.artist, o.playing, o.duration, o.can_next, o.can_prev, o.can_seek, o.sources)
            && (self.now() - o.now()).abs() < 1.5
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    /// Sessions came or went; look again.
    Sessions,
    /// Something about the current one changed.
    Changed,
    /// Title or cover changed.
    Song,
    Toggle,
    Next,
    Prev,
    Seek(f64),
    /// Follow the next app that has something to play.
    Other,
    Players,
    Preview(u64, Button),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Previous,
    Play,
    Pause,
    Next,
}

/// Window previews need only the transport state, even for players that are not current.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    pub key: u64,
    pub app: String,
    pub playing: bool,
    pub can_play_pause: bool,
    pub can_prev: bool,
    pub can_next: bool,
}

struct Transport {
    key: u64,
    app: String,
    session: Session,
    token: i64,
}
impl Transport {
    fn new(key: u64, session: Session, tx: &Sender<Cmd>) -> Result<Self> {
        let app = session.SourceAppUserModelId()?.to_string();
        let tx = tx.clone();
        let token = session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tx.send(Cmd::Players);
            Ok(())
        }))?;
        Ok(Self { key, app, session, token })
    }

    fn state(&self) -> Result<Player> {
        let info = self.session.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        Ok(Player {
            key: self.key,
            app: self.app.clone(),
            playing,
            can_play_pause: c.IsPlayPauseToggleEnabled()? || if playing { c.IsPauseEnabled()? } else { c.IsPlayEnabled()? },
            can_prev: c.IsPreviousEnabled()?,
            can_next: c.IsNextEnabled()?,
        })
    }

    fn press(&self, button: Button) -> Result<()> {
        let s = &self.session;
        let info = s.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        match button {
            Button::Previous if c.IsPreviousEnabled()? => {
                s.TrySkipPreviousAsync()?;
            }
            Button::Next if c.IsNextEnabled()? => {
                s.TrySkipNextAsync()?;
            }
            Button::Pause if playing && c.IsPauseEnabled()? => {
                s.TryPauseAsync()?;
            }
            Button::Play if !playing && c.IsPlayEnabled()? => {
                s.TryPlayAsync()?;
            }
            Button::Play | Button::Pause if playing == (button == Button::Pause) && c.IsPlayPauseToggleEnabled()? => {
                s.TryTogglePlayPauseAsync()?;
            }
            _ => {}
        }
        Ok(())
    }
}
impl Drop for Transport {
    fn drop(&mut self) {
        let _ = self.session.RemovePlaybackInfoChanged(self.token);
    }
}

const TICKS: f64 = 1e7;
const MAX_ART_BYTES: u64 = 4 * 1024 * 1024;
const HUB_QUEUE_CAP: usize = 64;

fn cover_bytes(r: &IRandomAccessStreamReference) -> Option<Vec<u8>> {
    let s = r.OpenReadAsync().ok()?.join().ok()?;
    let n = s.Size().ok()?;
    if n == 0 || n > MAX_ART_BYTES {
        return None;
    }
    let rd = DataReader::CreateDataReader(&s.GetInputStreamAt(0).ok()?).ok()?;
    rd.LoadAsync(n as u32).ok()?.join().ok()?;
    let mut b = vec![0u8; n as usize];
    rd.ReadBytes(&mut b).ok()?;
    Some(b)
}

fn cover(r: &IRandomAccessStreamReference) -> Option<Pixels> {
    let b = cover_bytes(r)?;
    image::decode(&b, 400).ok()
}

struct Watch {
    session: Session,
    tokens: [i64; 3],
}
impl Watch {
    fn new(session: Session, tx: &Sender<Cmd>) -> Result<Watch> {
        let send = |c: Cmd| {
            let tx = tx.clone();
            move || {
                let _ = tx.send(c);
                Ok(())
            }
        };
        let (a, b, c) = (send(Cmd::Song), send(Cmd::Changed), send(Cmd::Changed));
        let tokens = [
            session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| a()))?,
            session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| b()))?,
            session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| c()))?,
        ];
        Ok(Watch { session, tokens })
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.tokens[0]);
        let _ = self.session.RemovePlaybackInfoChanged(self.tokens[1]);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.tokens[2]);
    }
}

fn read(s: &Session, song: &(String, String, Option<Arc<Pixels>>), sources: usize) -> Result<Track> {
    let i = s.GetPlaybackInfo()?;
    let c = i.Controls()?;
    let t = s.GetTimelineProperties()?;
    let playing = i.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let end = t.EndTime()?.Duration as f64 / TICKS - t.StartTime()?.Duration as f64 / TICKS;
    // The position is as old as its timestamp says.
    let stamp = t.LastUpdatedTime()?.UniversalTime as f64 / TICKS - 11_644_473_600.0;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let age = if playing && stamp > 1e9 { (now - stamp).clamp(0.0, 6.0 * 3600.0) } else { 0.0 };
    Ok(Track {
        app: s.SourceAppUserModelId()?.to_string(),
        title: song.0.clone(),
        artist: song.1.clone(),
        cover: song.2.clone(),
        playing,
        position: (t.Position()?.Duration as f64 / TICKS + age).max(0.0),
        duration: end.max(0.0),
        at: Instant::now(),
        can_next: c.IsNextEnabled()?,
        can_prev: c.IsPreviousEnabled()?,
        can_seek: c.IsPlaybackPositionEnabled()? && end > 0.0,
        sources,
    })
}

enum MediaHubMsg {
    User(Cmd),
    Wake,
    Stop,
}

/// Handle to the hub-backed GSMTC media session worker with bounded queue and join deadline.
pub struct MediaHubHandle {
    tx: SyncSender<MediaHubMsg>,
    done: Arc<(Mutex<bool>, Condvar)>,
    thread: Option<JoinHandle<()>>,
    hub: SubscriberHub<MediaSnapshot>,
    activity_id: Option<u64>,
}

impl MediaHubHandle {
    pub fn send(&self, cmd: Cmd) -> bool {
        match self.tx.try_send(MediaHubMsg::User(cmd)) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => false,
        }
    }

    pub fn is_finished(&self) -> bool {
        *self.done.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn shutdown(mut self, deadline: Duration) -> bool {
        if let Some(id) = self.activity_id.take() {
            self.hub.remove_activity_listener(id);
        }
        self.hub.cancel();
        let _ = self.tx.try_send(MediaHubMsg::Stop);
        let (lock, cvar) = &*self.done;
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let (guard, _) = cvar.wait_timeout_while(guard, deadline, |finished| !*finished).unwrap_or_else(|e| e.into_inner());
        let finished = *guard;
        drop(guard);
        if finished {
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
        }
        finished
    }
}

impl Drop for MediaHubHandle {
    fn drop(&mut self) {
        if let Some(id) = self.activity_id.take() {
            self.hub.remove_activity_listener(id);
        }
        let _ = self.tx.try_send(MediaHubMsg::Stop);
    }
}

struct HubTransport {
    key: u64,
    app: String,
    session: Session,
    token: i64,
}

impl HubTransport {
    fn new(key: u64, session: Session, tx: &SyncSender<MediaHubMsg>) -> Result<Self> {
        let app = session.SourceAppUserModelId()?.to_string();
        let tx = tx.clone();
        let token = session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tx.try_send(MediaHubMsg::User(Cmd::Players));
            Ok(())
        }))?;
        Ok(Self { key, app, session, token })
    }

    fn state(&self) -> Result<Player> {
        let info = self.session.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        Ok(Player {
            key: self.key,
            app: self.app.clone(),
            playing,
            can_play_pause: c.IsPlayPauseToggleEnabled()? || if playing { c.IsPauseEnabled()? } else { c.IsPlayEnabled()? },
            can_prev: c.IsPreviousEnabled()?,
            can_next: c.IsNextEnabled()?,
        })
    }

    fn press(&self, button: Button) -> Result<()> {
        let s = &self.session;
        let info = s.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        match button {
            Button::Previous if c.IsPreviousEnabled()? => {
                s.TrySkipPreviousAsync()?;
            }
            Button::Next if c.IsNextEnabled()? => {
                s.TrySkipNextAsync()?;
            }
            Button::Pause if playing && c.IsPauseEnabled()? => {
                s.TryPauseAsync()?;
            }
            Button::Play if !playing && c.IsPlayEnabled()? => {
                s.TryPlayAsync()?;
            }
            Button::Play | Button::Pause if playing == (button == Button::Pause) && c.IsPlayPauseToggleEnabled()? => {
                s.TryTogglePlayPauseAsync()?;
            }
            _ => {}
        }
        Ok(())
    }
}

impl Drop for HubTransport {
    fn drop(&mut self) {
        let _ = self.session.RemovePlaybackInfoChanged(self.token);
    }
}

struct HubWatch {
    session: Session,
    tokens: [i64; 3],
}

impl HubWatch {
    fn new(session: Session, tx: &SyncSender<MediaHubMsg>) -> Result<Self> {
        let send = |c: Cmd| {
            let tx = tx.clone();
            move || {
                let _ = tx.try_send(MediaHubMsg::User(c));
                Ok(())
            }
        };
        let (a, b, c) = (send(Cmd::Song), send(Cmd::Changed), send(Cmd::Changed));
        let tokens = [
            session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| a()))?,
            session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| b()))?,
            session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| c()))?,
        ];
        Ok(Self { session, tokens })
    }
}

impl Drop for HubWatch {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.tokens[0]);
        let _ = self.session.RemovePlaybackInfoChanged(self.tokens[1]);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.tokens[2]);
    }
}

fn to_media_snapshot(t: Option<&Track>, album: &str, art_bytes: Option<&Arc<Vec<u8>>>, player_index: usize) -> MediaSnapshot {
    match t {
        Some(track) => MediaSnapshot {
            app_id: track.app.clone(),
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: album.to_string(),
            playing: track.playing,
            can_seek: track.can_seek,
            can_next: track.can_next,
            can_prev: track.can_prev,
            position_ms: (track.position * 1000.0).max(0.0) as u64,
            duration_ms: (track.duration * 1000.0).max(0.0) as u64,
            updated_at_ms: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64),
            rate: 1.0,
            volume: 1.0,
            muted: false,
            sources: track.sources,
            player_index,
            art: art_bytes.cloned(),
        },
        None => MediaSnapshot::default(),
    }
}

/// Starts a shared GSMTC media worker publishing `MediaSnapshot` into `hub` (and optionally
/// forwarding `Track` / `Player` updates to `post` / `post_players`).
/// Suspends all per-session WinRT handlers and polling when `hub.subscriber_count() == 0`.
pub fn start_with_hub(
    hub: SubscriberHub<MediaSnapshot>,
    post: Option<Post<Option<Track>>>,
    post_players: Option<Post<Vec<Player>>>,
) -> MediaHubHandle {
    let (tx, rx) = sync_channel::<MediaHubMsg>(HUB_QUEUE_CAP);
    let own = tx.clone();
    let wake_tx = tx.clone();
    let activity_id = hub.on_activity(Arc::new(move |_| {
        let _ = wake_tx.try_send(MediaHubMsg::Wake);
    }));
    let done = Arc::new((Mutex::new(false), Condvar::new()));
    let done_worker = Arc::clone(&done);
    let hub_worker = hub.clone();

    let thread = std::thread::Builder::new()
        .name("media-hub".into())
        .stack_size(512 * 1024)
        .spawn(move || {
            struct DoneGuard(Arc<(Mutex<bool>, Condvar)>);
            impl Drop for DoneGuard {
                fn drop(&mut self) {
                    let (lock, cvar) = &*self.0;
                    *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
                    cvar.notify_all();
                }
            }
            let _done_guard = DoneGuard(done_worker);
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            let Ok(m) = Manager::RequestAsync().and_then(|a| a.join()) else { return };
            let send = own.clone();
            let cur_tok = m
                .CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = send.try_send(MediaHubMsg::User(Cmd::Sessions));
                    Ok(())
                }))
                .ok();
            let send = own.clone();
            let ses_tok = m
                .SessionsChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = send.try_send(MediaHubMsg::User(Cmd::Sessions));
                    Ok(())
                }))
                .ok();

            let mut watch: Option<HubWatch> = None;
            let mut picked: Option<String> = None;
            let mut song: (String, String, Option<Arc<Pixels>>) = (String::new(), String::new(), None);
            let mut album = String::new();
            let mut art_bytes: Option<Arc<Vec<u8>>> = None;
            let mut last: Option<Track> = None;
            let mut last_snap: Option<MediaSnapshot> = None;
            let mut cmd = Cmd::Sessions;
            let mut transports: Vec<HubTransport> = Vec::new();
            let mut players = Vec::new();
            let mut sequence = 0;
            let mut all: Vec<Session> = vec![];

            loop {
                if hub_worker.is_cancelled() {
                    break;
                }
                if !hub_worker.is_active() {
                    watch = None;
                    transports.clear();
                    all.clear();
                    match rx.recv() {
                        Ok(MediaHubMsg::Stop) | Err(_) => break,
                        Ok(MediaHubMsg::Wake) | Ok(MediaHubMsg::User(_)) => {
                            cmd = Cmd::Sessions;
                            continue;
                        }
                    }
                }
                if cmd == Cmd::Sessions {
                    all = m.GetSessions().map(|v| v.into_iter().collect()).unwrap_or_default();
                    transports = all
                        .iter()
                        .filter_map(|s| {
                            sequence += 1;
                            HubTransport::new(sequence, s.clone(), &own).ok()
                        })
                        .collect();
                }
                if let Cmd::Preview(key, button) = cmd {
                    if let Some(p) = transports.iter().find(|p| p.key == key) {
                        let _ = p.press(button);
                    }
                }
                if matches!(cmd, Cmd::Sessions | Cmd::Players) {
                    let next: Vec<_> = transports.iter().filter_map(|p| p.state().ok()).collect();
                    if players != next {
                        players = next;
                        if let Some(p) = &post_players {
                            p(players.clone());
                        }
                    }
                }
                let name = |s: &Session| s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
                if cmd == Cmd::Other && all.len() > 1 {
                    let at = watch.as_ref().and_then(|w| all.iter().position(|s| name(s) == name(&w.session))).unwrap_or(0);
                    picked = Some(name(&all[(at + 1) % all.len()]));
                }
                if matches!(cmd, Cmd::Sessions | Cmd::Other) || watch.is_none() {
                    let chosen = picked.as_ref().and_then(|p| all.iter().find(|s| name(s) == *p).cloned()).or_else(|| m.GetCurrentSession().ok());
                    let same = matches!((&watch, &chosen), (Some(w), Some(c)) if w.session == *c);
                    if !same {
                        watch = chosen.and_then(|c| HubWatch::new(c, &own).ok());
                        cmd = Cmd::Song;
                    }
                }
                let mut player_index = 0;
                if let Some(w) = &watch {
                    let s = &w.session;
                    player_index = all.iter().position(|x| *x == *s).unwrap_or(0);
                    let _ = match cmd {
                        Cmd::Toggle => s.TryTogglePlayPauseAsync().map(|_| ()),
                        Cmd::Next => s.TrySkipNextAsync().map(|_| ()),
                        Cmd::Prev => s.TrySkipPreviousAsync().map(|_| ()),
                        Cmd::Seek(t) => s.TryChangePlaybackPositionAsync((t * TICKS) as i64).map(|_| ()),
                        _ => Ok(()),
                    };
                    if cmd == Cmd::Song {
                        if let Ok(p) = s.TryGetMediaPropertiesAsync().and_then(|a| a.join()) {
                            let title = p.Title().map(|t| t.to_string()).unwrap_or_default();
                            let artist = p.Artist().map(|t| t.to_string()).unwrap_or_default();
                            album = p.AlbumTitle().map(|t| t.to_string()).unwrap_or_default();
                            let raw_art = p.Thumbnail().ok().and_then(|t| cover_bytes(&t));
                            let decoded = raw_art.as_deref().and_then(|b| image::decode(b, 400).ok());
                            let keep = song.0 == title && song.1 == artist && song.2.as_deref() == decoded.as_ref();
                            if !keep {
                                song = (title, artist, decoded.map(Arc::new));
                                art_bytes = raw_art.map(Arc::new);
                            }
                        }
                    }
                } else {
                    song = Default::default();
                    album.clear();
                    art_bytes = None;
                }
                let now = watch.as_ref().and_then(|w| read(&w.session, &song, all.len()).ok()).filter(|t| !t.title.is_empty());
                if now != last {
                    last = now.clone();
                    let snap = to_media_snapshot(now.as_ref(), &album, art_bytes.as_ref(), player_index);
                    if last_snap.as_ref() != Some(&snap) {
                        last_snap = Some(snap.clone());
                        hub_worker.publish(snap);
                    }
                    if let Some(p) = &post {
                        p(now);
                    }
                }
                match rx.recv() {
                    Ok(MediaHubMsg::Stop) | Err(_) => break,
                    Ok(MediaHubMsg::Wake) => cmd = Cmd::Sessions,
                    Ok(MediaHubMsg::User(c)) => cmd = c,
                }
                while cmd == Cmd::Changed {
                    match rx.try_recv() {
                        Ok(MediaHubMsg::Stop) => return,
                        Ok(MediaHubMsg::Wake) => {
                            cmd = Cmd::Sessions;
                            break;
                        }
                        Ok(MediaHubMsg::User(c)) => cmd = c,
                        Err(_) => break,
                    }
                }
            }
            if let Some(tok) = cur_tok {
                let _ = m.RemoveCurrentSessionChanged(tok);
            }
            if let Some(tok) = ses_tok {
                let _ = m.RemoveSessionsChanged(tok);
            }
        })
        .ok();

    if thread.is_none() {
        let (lock, cvar) = &*done;
        *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
        cvar.notify_all();
    }

    MediaHubHandle { tx, done, thread, hub, activity_id }
}

pub fn start(post: Post<Option<Track>>, post_players: Post<Vec<Player>>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("media", move || {
        let Ok(m) = Manager::RequestAsync().and_then(|a| a.join()) else { return };
        let send = own.clone();
        let _ = m.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Sessions);
            Ok(())
        }));
        let send = own.clone();
        let _ = m.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Sessions);
            Ok(())
        }));
        let mut watch: Option<Watch> = None;
        let mut picked: Option<String> = None;
        let mut song = (String::new(), String::new(), None);
        let mut last: Option<Track> = None;
        let mut cmd = Cmd::Sessions;
        let mut transports = Vec::new();
        let mut players = Vec::new();
        let mut sequence = 0;
        let mut all: Vec<Session> = vec![];
        loop {
            if cmd == Cmd::Sessions {
                all = m.GetSessions().map(|v| v.into_iter().collect()).unwrap_or_default();
                // A stale preview click must never control a replacement session.
                transports = all
                    .iter()
                    .filter_map(|s| {
                        sequence += 1;
                        Transport::new(sequence, s.clone(), &own).ok()
                    })
                    .collect();
            }
            if let Cmd::Preview(key, button) = cmd {
                if let Some(p) = transports.iter().find(|p| p.key == key) {
                    let _ = p.press(button);
                }
            }
            if matches!(cmd, Cmd::Sessions | Cmd::Players) {
                let next: Vec<_> = transports.iter().filter_map(|p| p.state().ok()).collect();
                if players != next {
                    players = next;
                    post_players(players.clone());
                }
            }
            let name = |s: &Session| s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
            if cmd == Cmd::Other && all.len() > 1 {
                let at = watch.as_ref().and_then(|w| all.iter().position(|s| name(s) == name(&w.session))).unwrap_or(0);
                picked = Some(name(&all[(at + 1) % all.len()]));
            }
            if matches!(cmd, Cmd::Sessions | Cmd::Other) || watch.is_none() {
                let chosen = picked.as_ref().and_then(|p| all.iter().find(|s| name(s) == *p).cloned()).or_else(|| m.GetCurrentSession().ok());
                let same = matches!((&watch, &chosen), (Some(w), Some(c)) if w.session == *c);
                if !same {
                    watch = chosen.and_then(|c| Watch::new(c, &own).ok());
                    cmd = Cmd::Song;
                }
            }
            if let Some(w) = &watch {
                let s = &w.session;
                let _ = match cmd {
                    Cmd::Toggle => s.TryTogglePlayPauseAsync().map(|_| ()),
                    Cmd::Next => s.TrySkipNextAsync().map(|_| ()),
                    Cmd::Prev => s.TrySkipPreviousAsync().map(|_| ()),
                    Cmd::Seek(t) => s.TryChangePlaybackPositionAsync((t * TICKS) as i64).map(|_| ()),
                    _ => Ok(()),
                };
                if cmd == Cmd::Song {
                    if let Ok(p) = s.TryGetMediaPropertiesAsync().and_then(|a| a.join()) {
                        let title = p.Title().map(|t| t.to_string()).unwrap_or_default();
                        let artist = p.Artist().map(|t| t.to_string()).unwrap_or_default();
                        let new = p.Thumbnail().ok().and_then(|t| cover(&t));
                        // Keep the same picture object when nothing changed, so nothing is redrawn.
                        let keep = song.0 == title && song.1 == artist && song.2.as_deref() == new.as_ref();
                        if !keep {
                            song = (title, artist, new.map(Arc::new));
                        }
                    }
                }
            } else {
                song = Default::default();
            }
            let now = watch.as_ref().and_then(|w| read(&w.session, &song, all.len()).ok()).filter(|t| !t.title.is_empty());
            if now != last {
                last = now.clone();
                post(now);
            }
            cmd = match rx.recv() {
                Ok(c) => c,
                Err(_) => break,
            };
            // Players announce every change several times over.
            while cmd == Cmd::Changed {
                match rx.try_recv() {
                    Ok(c) => cmd = c,
                    Err(_) => break,
                }
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_media_snapshot_maps_track_and_empty_state() {
        let empty = to_media_snapshot(None, "", None, 0);
        assert_eq!(empty, MediaSnapshot::default());

        let t = Track {
            app: "Spotify.exe".into(),
            title: "Track".into(),
            artist: "Artist".into(),
            cover: None,
            playing: true,
            position: 12.5,
            duration: 180.0,
            at: Instant::now(),
            can_next: true,
            can_prev: true,
            can_seek: true,
            sources: 2,
        };
        let snap = to_media_snapshot(Some(&t), "Album", None, 1);
        assert_eq!(snap.app_id, "Spotify.exe");
        assert_eq!(snap.title, "Track");
        assert_eq!(snap.album, "Album");
        assert!(snap.playing);
        assert!(snap.can_seek);
        assert_eq!(snap.position_ms, 12_500);
        assert_eq!(snap.duration_ms, 180_000);
        assert_eq!(snap.sources, 2);
        assert_eq!(snap.player_index, 1);
    }
}
