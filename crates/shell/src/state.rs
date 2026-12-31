//! Everything the interface can show, and everything it can ask for.
use goat_compose::Bitmap;
use goat_core::agents::{Agent, Phase};
use goat_core::color::{Color, Palette};
use goat_core::config::{effective_profile, AdaptiveBudget, Agents, AppsOn, Config, Island, PerformanceProfile};
use goat_core::date::{minutes, Date};
use goat_core::edit::TextBox;
use goat_core::feeds::{Town, Weather};
use goat_core::ics::Event;
use goat_core::looks::DesignTokens;
use goat_core::release::{Release, Version};
use goat_core::stash::{Sort, Stash};
use goat_core::store::{OwnEvent, ScreenTime, Todo, WorkspaceProfileStore};
use goat_core::support::{CapabilityMatrix, CapabilityProbe, CapabilityStatus, ControlKind};
use goat_core::tasks::Task;
use goat_core::usage::Plan;
use goat_platform as os;
use goat_platform::image::Pixels;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Something that can be shown in a piece of glass.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Island(Island),
    Home,
    Start,
    Code,
    /// What was copied, to choose from.
    Clips,
    /// The screenshot that was just taken.
    Shot,
    /// A new version, and what is new in it.
    Update,
    Switcher,
    Quick(Quick),
    Widget(Island),
    Weather,
    /// The windows of one app.
    Windows(String),
    /// One of them, taken from there by the pointer.
    Carried(isize),
    Menu(Menu),
    Tip(String),
    Settings(Page),
    Welcome(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quick {
    Main,
    Tray,
    Wifi,
    Bluetooth,
    Sound,
    Power,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SwitcherMode {
    #[default]
    AltTab,
    MissionControl,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Menu {
    App(String),
    StartApp(String),
    /// Asks first: many uninstallers do not.
    Uninstall(String),
    File(String),
    Bar,
    Power,
    /// The languages to choose from.
    Language,
    Stash(u64),
    /// A program that may have nothing but its icon in the notification area.
    Tray(Option<u32>, String),
    Window(isize),
    Snap(isize),
}

/// Sub-sections inside `Page::Island` so each screen stays short and fast to render/scroll.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IslandSection {
    #[default]
    Overview,
    Display,
    Behaviour,
    Popups,
    Tabs,
    Features,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Look,
    Bar,
    Island,
    Home,
    Search,
    Alerts,
    Keys,
    Ai,
    Feeds,
    Privacy,
    Diagnostics,
    About,
}
impl Page {
    pub const ALL: [Page; 13] = [
        Page::General,
        Page::Look,
        Page::Bar,
        Page::Island,
        Page::Home,
        Page::Search,
        Page::Alerts,
        Page::Keys,
        Page::Ai,
        Page::Feeds,
        Page::Privacy,
        Page::Diagnostics,
        Page::About,
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Stash,
    Todo,
    Notes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    Search,
    Todo,
    Agenda,
    Timer,
    WifiPassword,
    Town,
    Github,
    Calendar,
    /// A file or address with limits.
    Limits,
    Name,
    Font,
    Filter,
    /// The search in what was copied.
    Clips,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Slide {
    Volume,
    Brightness(isize),
    App(String),
    Seek,
    Tint,
    IconSize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

/// A change to the settings.
pub type Change = Rc<dyn Fn(&mut Config)>;

/// Which programs of Claude tell its limits. Claude Code has to be connected; the app is read as well then.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Claude {
    Off,
    App,
    Code,
}

/// What happens when something is clicked.
#[derive(Clone)]
pub enum Act {
    None,
    Open(What),
    Toggle(What),
    Close,
    App(String),
    Windows(String),
    Launch(String),
    Admin(String),
    NewWindow(String),
    Pin(String),
    Unpin(String),
    StartPin(String, bool),
    Uninstall(String),
    HideApp(String),
    ChooseIcon(String),
    ResetIcon(String),
    CloseApp(String),
    EndTask(String),
    EndProcess(u32),
    Window(isize),
    ShowDesktop,
    CloseWindow(isize),
    MissionControl,
    WindowPalette(isize),
    SnapWindow(isize, goat_core::layout::SnapPreset),
    UndoSnap(isize),
    MoveToMonitor(isize, isize),
    ToggleTopmost(isize),
    MinimizeWindow(isize),
    MaximizeWindow(isize),
    ApplyProfile(String),
    SaveProfile(String),
    Media(os::media::Cmd),
    Timer(i64),
    Focus,
    TimerPause,
    TimerStop,
    Tab(Tab),
    /// Copy it and put it where the user was writing.
    Paste(u64),
    StashCopy(u64),
    StashPin(u64),
    StashDelete(u64),
    StashClear,
    Sort(Sort),
    /// Draw on a picture.
    Edit(String),
    TodoDone(usize),
    TodoDelete(usize),
    NoteOpen(u32),
    /// Show a thread of T3 Code.
    Agent(String),
    NoteDismiss(u32),
    NotesClear,
    CopyCode,
    Day(Date),
    Month,
    EventDelete(usize),
    Field(Field),
    Submit(Field),
    Slide(Slide),
    Result(usize),
    Session(Session),
    Wifi(bool),
    RefreshWifi,
    Bluetooth(bool),
    Connect(String, bool),
    Disconnect,
    Output(String),
    Mixer,
    Mute,
    MuteApp(String, bool),
    Mode(os::power::Mode),
    Plan(u128),
    Tray(usize),
    TrayMenu(usize),
    Wallpaper(String),
    ScreenDay(i64),
    Url(String),
    Reveal(String),
    Copy(String),
    Town(Town),
    Set(Change),
    Autostart(bool),
    Claude(Claude),
    /// Save a single Dynamic Island config key (`table`, `key`, TOML value).
    IslandSet(&'static str, &'static str, String),
    /// Toggle a Dynamic Island tab panel on or off.
    IslandTogglePanel(&'static str),
    /// Navigate to a sub-page inside `Page::Island`.
    IslandSection(IslandSection),
    ExitSafeMode,
    PauseClipboard,
    ResumeClipboard,
    ArmPurgeLegacyClipboard(bool),
    PurgeLegacyClipboard,
    ArmClearScreenTime(bool),
    ClearScreenTime,
    ArmClearCache(bool),
    ClearCache,
    CopyDiagnostics,
    OpenSettingsUri(String),
    Update,
    ColorPicker,
    Quit,
    RestartExplorer,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IconRef {
    Glyph(char),
    App(String),
    File(String),
}

#[derive(Clone)]
pub struct Hit {
    pub title: String,
    pub sub: String,
    pub icon: IconRef,
    pub act: Act,
    pub kind: &'static str,
    /// Further things to do: glyph, name, action.
    pub more: Vec<(char, &'static str, Act)>,
    pub score: i32,
}

#[derive(Clone, Debug)]
pub struct Timer {
    pub total: i64,
    pub ends: Instant,
    pub paused: Option<Duration>,
    pub focus: bool,
}
impl Timer {
    pub fn left(&self) -> Duration {
        self.paused.unwrap_or_else(|| self.ends.saturating_duration_since(Instant::now()))
    }
}

/// Something the pill says for a few seconds.
#[derive(Clone, Debug)]
pub struct Toast {
    pub note: os::notify::Note,
    pub until: Instant,
    /// Where a click leads.
    pub to: To,
}
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    /// Whoever sent it.
    Sender,
    /// A thread of T3 Code.
    Thread(String),
    Update,
}

/// What is known about new versions.
#[derive(Clone, Debug, Default)]
pub struct Update {
    /// The newest one, which may be the one that is running.
    pub release: Option<Release>,
    pub stage: Stage,
    /// When GitHub answered last, in local time.
    pub looked: Option<i64>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Rest,
    Looking,
    Fetching(f32),
    /// In place; this copy is about to end.
    Ready,
    Failed(String),
}
impl Update {
    /// A version newer than this one.
    pub fn newer(&self) -> Option<&Release> {
        self.release.as_ref().filter(|r| r.version > Version::own())
    }
    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Fetching(_) | Stage::Ready)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub digits: String,
    pub from: String,
    pub copied: bool,
    pub until: Instant,
}

/// A screenshot the pill has on offer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub id: u64,
    pub until: Instant,
    /// Its picture is still on the way there.
    pub away: bool,
}

/// What the pill is showing while closed; the first that applies.
#[derive(Clone, Debug, PartialEq)]
pub enum Pill {
    /// Agents that wait or work, when there is nothing else to tell.
    Agents,
    Volume,
    Toast,
    Shot,
    Code,
    Timer,
    Media,
    /// When it starts, and its title.
    Next(i64, String),
    Idle,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LegacyPrivateStatus {
    pub island: goat_island::LegacyPrivateReport,
    pub stash_codes: usize,
}

impl LegacyPrivateStatus {
    pub fn any(&self) -> bool {
        self.island.has_legacy_private() || self.stash_codes > 0
    }
}

pub struct State {
    pub cfg: Config,
    pub look: os::util::SystemLook,
    pub pal: Palette,
    /// Taken from the wallpaper.
    pub accent: Color,
    /// Local time in seconds.
    pub now: i64,
    pub user: String,

    pub apps: Vec<os::apps::App>,
    pub wins: Vec<os::wins::Win>,
    /// Window → app id.
    pub owner: HashMap<isize, String>,
    pub names: HashMap<String, String>,
    pub active: isize,
    pub attention: HashSet<isize>,
    pub tasks: Vec<Task>,
    pub order: Vec<String>,
    pub taskbar_pins: Vec<String>,
    /// The same pins as Windows keeps them.
    pub shortcuts: Vec<goat_core::tasks::Shortcut>,
    pub logo: std::cell::OnceCell<Rc<Bitmap>>,
    pub icons: RefCell<HashMap<String, Option<Rc<Bitmap>>>>,
    pub wanted: RefCell<HashSet<String>>,

    pub track: Option<os::media::Track>,
    pub players: Vec<os::media::Player>,
    pub cover: Option<(Arc<Pixels>, Rc<Bitmap>, Option<Color>)>,
    pub levels: [f32; os::audio::BANDS],
    pub sound: os::audio::Sound,
    pub mixer: bool,
    pub net: os::net::Net,
    pub battery: Option<os::power::Battery>,
    pub screens: Vec<os::power::Screen>,
    pub mode: Option<os::power::Mode>,
    pub plans: Vec<os::power::Plan>,
    pub in_use: os::privacy::InUse,

    pub stats: os::stats::Stats,
    pub cpu: VecDeque<f32>,
    pub traffic: VecDeque<(f32, f32)>,
    pub top: Vec<os::stats::Process>,

    pub notes: Vec<os::notify::Note>,
    pub notes_denied: bool,
    pub toast: Option<Toast>,
    /// The threads of T3 Code, once they are known.
    pub agents: Option<Vec<Agent>>,
    pub code: Option<Code>,
    pub shot: Option<Shot>,
    pub volume_until: Option<Instant>,
    pub tray: Vec<os::tray::Icon>,

    pub weather: Option<Weather>,
    pub towns: Vec<Town>,
    pub events: Vec<Event>,
    pub own: Vec<OwnEvent>,
    pub todos: Vec<Todo>,
    pub stash: Stash,
    pub screen: ScreenTime,
    pub accounts: Vec<Plan>,
    pub found: crate::jobs::Found,
    pub github: Vec<(Date, u8, u32)>,
    pub update: Update,
    pub wallpaper: Option<Rc<Bitmap>>,
    pub wallpapers: Vec<String>,
    pub recent: Vec<(String, String)>,
    pub timer: Option<Timer>,

    // The interface itself.
    pub tab: Tab,
    pub day: Date,
    pub month: bool,
    pub drafts: BTreeMap<Field, TextBox>,
    pub field: Option<Field>,
    pub results: Vec<Hit>,
    /// What the list of copied things shows, and which part of them.
    pub clips: Vec<u64>,
    pub sort: Sort,
    /// Which of them, in search, in that list and in the switcher.
    pub selected: usize,
    pub screen_day: i64,
    pub wifi_ask: Option<String>,
    pub switch: Vec<isize>,
    pub switcher_mode: SwitcherMode,
    pub mru: Vec<isize>,
    pub monitors: Vec<os::util::Monitor>,
    pub snap_undo: goat_core::layout::SnapUndoStack,
    pub corner_tracker: goat_core::layout::CornerTracker,
    pub show_desktop_journal: goat_core::layout::ShowDesktopJournal,
    pub profiles: WorkspaceProfileStore,
    pub search_generation: u64,
    pub window_virtual_desktops: HashMap<isize, bool>,
    pub protected_windows: HashSet<isize>,
    pub monitor: isize,
    /// The main one of the screens with a bar.
    pub main: isize,
    pub claude_ready: bool,
    pub autostart: bool,
    pub safe_mode: bool,
    pub persistent_safe_mode: bool,
    pub game_active: bool,
    pub high_contrast: bool,
    pub clip_paused: bool,
    pub legacy_private: Option<LegacyPrivateStatus>,
    pub confirm_purge_legacy: Option<Instant>,
    pub confirm_clear_screen_time: Option<Instant>,
    pub confirm_clear_cache: Option<Instant>,
    pub capabilities: CapabilityMatrix,
    pub diag_mode: &'static str,
    pub diag_gpu_generation: u64,
    pub diag_gpu_recoveries: u64,
    pub diag_hook_healthy: bool,
    pub diag_conflict_count: usize,
    pub diag_refusal_count: usize,
    pub pending_close: HashMap<isize, Instant>,
    pub island_cfg: goat_island::IslandSettingsSnapshot,
    pub island_section: IslandSection,
    /// Custom user-dragged top-left position (DIP) of the Settings sheet, if moved.
    pub settings_pos: Option<(f32, f32)>,
    pub settings_dragging: bool,
}

impl State {
    pub fn new(cfg: Config, look: os::util::SystemLook) -> State {
        let accent = goat_core::color::rgb(0x7aa2f7);
        let now = os::util::local_now();
        State {
            pal: Palette::new(true, accent, cfg.look.tint),
            cfg,
            look,
            accent,
            now,
            user: String::new(),
            apps: vec![],
            wins: vec![],
            owner: Default::default(),
            names: Default::default(),
            active: 0,
            attention: Default::default(),
            agents: None,
            tasks: vec![],
            order: vec![],
            taskbar_pins: vec![],
            shortcuts: vec![],
            logo: Default::default(),
            icons: Default::default(),
            wanted: Default::default(),
            track: None,
            players: vec![],
            cover: None,
            levels: Default::default(),
            sound: Default::default(),
            mixer: false,
            net: Default::default(),
            battery: None,
            screens: vec![],
            mode: None,
            plans: vec![],
            in_use: Default::default(),
            stats: Default::default(),
            cpu: Default::default(),
            traffic: Default::default(),
            top: vec![],
            notes: vec![],
            notes_denied: false,
            toast: None,
            code: None,
            shot: None,
            volume_until: None,
            tray: vec![],
            weather: None,
            towns: vec![],
            events: vec![],
            own: vec![],
            todos: vec![],
            stash: Default::default(),
            screen: Default::default(),
            accounts: vec![],
            found: Default::default(),
            github: vec![],
            update: Update::default(),
            wallpaper: None,
            wallpapers: vec![],
            recent: vec![],
            timer: None,
            tab: Tab::Stash,
            day: Date::of(now),
            month: false,
            drafts: Default::default(),
            field: None,
            results: vec![],
            clips: vec![],
            sort: Sort::All,
            selected: 0,
            screen_day: 0,
            wifi_ask: None,
            switch: vec![],
            switcher_mode: SwitcherMode::AltTab,
            mru: vec![],
            monitors: vec![],
            snap_undo: Default::default(),
            corner_tracker: Default::default(),
            show_desktop_journal: Default::default(),
            profiles: WorkspaceProfileStore::with_builtins(),
            search_generation: 0,
            window_virtual_desktops: HashMap::new(),
            protected_windows: HashSet::new(),
            monitor: 0,
            main: 0,
            claude_ready: false,
            autostart: false,
            safe_mode: false,
            persistent_safe_mode: false,
            game_active: false,
            high_contrast: false,
            clip_paused: false,
            legacy_private: None,
            confirm_purge_legacy: None,
            confirm_clear_screen_time: None,
            confirm_clear_cache: None,
            capabilities: CapabilityMatrix::default(),
            diag_mode: "Coexist",
            diag_gpu_generation: 1,
            diag_gpu_recoveries: 0,
            diag_hook_healthy: true,
            diag_conflict_count: 0,
            diag_refusal_count: 0,
            pending_close: HashMap::new(),
            island_cfg: goat_island::IslandSettingsSnapshot::default(),
            island_section: IslandSection::Overview,
            settings_pos: None,
            settings_dragging: false,
        }
    }
    pub fn effective_performance_profile(&self) -> PerformanceProfile {
        let on_battery_saver = self.battery.is_some_and(|b| b.saver);
        let presentation_focus = self.cfg.alerts.do_not_disturb || self.timer.as_ref().is_some_and(|t| t.focus && t.paused.is_none());
        effective_profile(self.cfg.performance.profile, self.cfg.performance.auto_adapt, on_battery_saver, self.game_active, presentation_focus)
    }
    pub fn adaptive_budget(&self) -> AdaptiveBudget {
        AdaptiveBudget::for_profile(self.effective_performance_profile())
    }
    pub fn design_tokens(&self, scale: f32) -> DesignTokens {
        let reduced_motion = !self.look.animations || self.adaptive_budget().reduced_motion;
        DesignTokens::for_look_with_system(&self.cfg.look, self.pal.dark, Some(self.accent), self.high_contrast, reduced_motion, scale)
    }
    pub fn capability_probe(&self) -> CapabilityProbe {
        let has_power = self.mode.is_some() || !self.plans.is_empty() || self.battery.is_some();
        CapabilityProbe {
            wifi: self.net.wifi,
            wifi_location_blocked: self.net.blocked,
            bluetooth: self.net.bluetooth,
            brightness: !self.screens.is_empty(),
            audio: !self.sound.devices.is_empty(),
            mic: !self.in_use.microphone.is_empty(),
            energy_saver: has_power.then_some(self.battery.is_some_and(|b| b.saver) || self.mode == Some(os::power::Mode::Efficiency)),
            night_light: None,
            nearby: None,
            hotspot: None,
            airplane: None,
            live_captions: false,
            project: false,
            store_packaged: false,
        }
    }
    pub fn refresh_capabilities(&mut self) {
        self.capabilities = CapabilityMatrix::from_probe(&self.capability_probe());
    }
    pub fn diagnostics_snapshot(&self, data_dir: &std::path::Path, update_check_enabled: bool, auto_install_enabled: bool) -> DiagnosticsSnapshot {
        let tracker = if self.diag_mode == "Trial" {
            goat_core::store::CrashTracker::default()
        } else {
            goat_core::store::CrashTracker::load_from(data_dir)
        };
        let (working_set_bytes, handle_count) = process_memory_and_handles();
        DiagnosticsSnapshot {
            version: env!("CARGO_PKG_VERSION"),
            arch: std::env::consts::ARCH,
            windows_build: windows_build_string(),
            mode: self.diag_mode,
            performance_profile: profile_name(self.effective_performance_profile()),
            auto_adapt: self.cfg.performance.auto_adapt,
            d3d11_generation: self.diag_gpu_generation,
            d3d11_recoveries: self.diag_gpu_recoveries,
            hook_healthy: self.diag_hook_healthy,
            conflict_count: self.diag_conflict_count,
            refusal_count: self.diag_refusal_count,
            working_set_bytes,
            handle_count,
            shell_config_exists: data_dir.join("config.toml").exists(),
            island_config_exists: data_dir.join("Island").join("config.toml").exists(),
            crash_log_exists: data_dir.join("crash.txt").exists(),
            persistent_safe_mode: self.persistent_safe_mode || tracker.persistent_safe_mode,
            crash_streak_count: tracker.recent_crashes.len(),
            update_check_enabled,
            auto_install_enabled,
            capabilities: self.capabilities.clone(),
        }
    }
    pub fn redacted_diagnostics(&self) -> String {
        let data_dir = os::util::data_dir();
        let snap = self.diagnostics_snapshot(&data_dir, crate::update::CHECK_UPDATES_ENABLED, crate::update::AUTO_INSTALL_ENABLED);
        format_diagnostics_report(&snap)
    }
    pub fn today(&self) -> Date {
        Date::of(self.now)
    }
    pub fn h24(&self) -> bool {
        use goat_core::config::Clock;
        match self.cfg.general.clock {
            Clock::Auto => self.look.h24,
            Clock::H24 => true,
            Clock::H12 => false,
        }
    }
    pub fn clock(&self, minutes: i64) -> String {
        goat_core::date::clock(minutes, self.h24())
    }
    pub fn draft(&self, f: Field) -> &str {
        self.drafts.get(&f).map_or("", |t| t.text.as_str())
    }
    /// Which of the listed clips to begin with: the one copied last. Those kept for good stand above
    /// it. In a search the best is always the first.
    pub fn newest(&self) -> usize {
        let kept = |id: &u64| self.stash.get(*id).is_some_and(|i| i.pinned);
        self.clips.iter().position(|id| !kept(id)).filter(|_| self.draft(Field::Clips).trim().is_empty()).unwrap_or(0)
    }
    /// The picture for an app or file, or nothing yet; a missing one is asked for.
    pub fn icon(&self, key: &str) -> Option<Rc<Bitmap>> {
        let icons = self.icons.borrow();
        match icons.get(key) {
            Some(i) => i.clone(),
            None => {
                self.wanted.borrow_mut().insert(key.to_string());
                None
            }
        }
    }
    /// The app behind a notification. Some programs send theirs under a name of their own.
    pub fn sender(&self, n: &os::notify::Note) -> String {
        let (id, name) = (&n.aumid, &n.app);
        let under = |a: &str| id.strip_prefix(a).is_some_and(|r| r.starts_with('.'));
        let app = self.apps.iter().find(|a| a.id == *id).or_else(|| self.apps.iter().filter(|a| under(&a.id)).max_by_key(|a| a.id.len()));
        app.or_else(|| self.apps.iter().find(|a| !name.is_empty() && a.name == *name)).map_or(id, |a| &a.id).clone()
    }
    pub fn app_name(&self, id: &str) -> String {
        if let Some(a) = self.app(id) {
            return a.name.clone();
        }
        self.names.get(id).cloned().unwrap_or_else(|| os::util::file_stem(id))
    }
    pub fn app(&self, id: &str) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.id == id)
    }
    pub fn pins(&self) -> &[String] {
        self.cfg.bar.pins.as_deref().unwrap_or(&self.taskbar_pins)
    }
    /// Whether the bar of a screen leaves out what is on the others.
    fn own_only(&self, monitor: isize) -> bool {
        let b = &self.cfg.bar;
        b.all_screens && (b.apps_on == AppsOn::Own || b.apps_on == AppsOn::MainAndOwn && monitor != self.main)
    }
    /// The app buttons of one screen.
    pub fn tasks_on(&self, monitor: isize) -> Vec<Task> {
        if !self.own_only(monitor) {
            return self.tasks.clone();
        }
        goat_core::tasks::only(&self.tasks, monitor == self.main, |h| self.wins.iter().any(|w| w.hwnd == h && w.monitor == monitor))
    }
    /// The windows an app button of that screen stands for, front to back. If they are all elsewhere, those.
    pub fn windows_on(&self, id: &str, monitor: isize) -> Vec<&os::wins::Win> {
        let all: Vec<_> = self.wins.iter().filter(|w| self.owner.get(&w.hwnd).is_some_and(|o| o == id)).collect();
        let own: Vec<_> = all.iter().copied().filter(|w| w.monitor == monitor).collect();
        if own.is_empty() || !self.own_only(monitor) {
            all
        } else {
            own
        }
    }
    pub fn pill(&self) -> Pill {
        let now = Instant::now();
        let toast = self.toast.as_ref().map(|t| t.until).filter(|t| *t > now);
        let shot = self.shot.map(|s| s.until).filter(|t| *t > now);
        if self.volume_until.is_some_and(|t| t > now) {
            Pill::Volume
        } else if shot.is_some() && shot > toast {
            // Of these two whichever came last.
            Pill::Shot
        } else if toast.is_some() {
            Pill::Toast
        } else if self.code.as_ref().is_some_and(|c| c.until > now) {
            Pill::Code
        } else if self.timer.is_some() {
            Pill::Timer
        } else if self.track.as_ref().is_some_and(|t| t.playing) {
            Pill::Media
        } else if let Some((start, title)) = self.next_event() {
            Pill::Next(start, title.into())
        } else if !self.busy_agents().is_empty() {
            Pill::Agents
        } else if self.track.is_some() {
            Pill::Media
        } else {
            Pill::Idle
        }
    }
    /// T3 Code, if it is installed.
    pub fn t3(&self) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.name.starts_with("T3 Code"))
    }
    /// The agents that wait for the user, or else those at work, if that is of interest.
    pub fn busy_agents(&self) -> Vec<&Agent> {
        let all = || self.agents.iter().flatten();
        let waiting: Vec<_> = all().filter(|a| a.phase.waits()).collect();
        if waiting.is_empty() && self.cfg.alerts.agents == Agents::All {
            all().filter(|a| a.phase == Phase::Working).collect()
        } else {
            waiting
        }
    }
    /// Does a program want the user?
    pub fn alert(&self, t: &Task) -> bool {
        t.windows.iter().any(|w| self.attention.contains(w)) || !t.windows.is_empty() && self.t3().is_some_and(|a| a.id == t.id) && self.agents.iter().flatten().any(|a| a.phase.waits())
    }
    /// The first event starting within the hour, own ones included.
    fn next_event(&self) -> Option<(i64, &str)> {
        let events = self.events.iter().filter(|e| !e.all_day).map(|e| (e.start, e.title.as_str()));
        // Without a time they are kept at midnight.
        let own = self.own.iter().filter(|e| minutes(e.start) != 0).map(|e| (e.start, e.title.as_str()));
        events.chain(own).filter(|e| (self.now - 300..=self.now + 3600).contains(&e.0)).min_by_key(|e| e.0)
    }
    /// Events of one day, own ones included, in order: start, end, title, place, index of an own event.
    pub fn agenda(&self, day: Date) -> Vec<(i64, i64, String, String, Option<usize>)> {
        let (a, b) = (day.at(0), day.add(1).at(0));
        let mut v: Vec<_> = self
            .events
            .iter()
            .filter(|e| e.start < b && e.end.max(e.start + 1) > a)
            .map(|e| (if e.all_day { a } else { e.start }, if e.all_day { b } else { e.end }, e.title.clone(), e.place.clone(), None))
            .collect();
        v.extend(self.own.iter().enumerate().filter(|(_, e)| e.start >= a && e.start < b).map(|(i, e)| (e.start, e.start, e.title.clone(), String::new(), Some(i))));
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
        v
    }
    pub fn unread(&self) -> usize {
        self.notes.len()
    }
}

pub fn profile_name(p: PerformanceProfile) -> &'static str {
    match p {
        PerformanceProfile::Eco => "Eco",
        PerformanceProfile::Balanced => "Balanced",
        PerformanceProfile::Performance => "Performance",
        PerformanceProfile::Gaming => "Gaming",
        PerformanceProfile::Presentation => "Presentation",
    }
}

pub fn runtime_mode(trial: bool, safe_mode: bool, replace_taskbar: bool) -> &'static str {
    if safe_mode {
        "SafeMode"
    } else if trial {
        "Trial"
    } else if replace_taskbar {
        "Enhanced"
    } else {
        "Coexist"
    }
}

pub fn process_memory_and_handles() -> (u64, u32) {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};
    unsafe {
        let proc = GetCurrentProcess();
        let mut handles = 0u32;
        let _ = GetProcessHandleCount(proc, &mut handles);
        let mut pmc = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
        let mem = if GetProcessMemoryInfo(proc, &mut pmc, pmc.cb).is_ok() { pmc.WorkingSetSize as u64 } else { 0 };
        (mem, handles)
    }
}

pub fn windows_build_string() -> String {
    use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
    const PATH: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let build = os::util::reg_text(HKEY_LOCAL_MACHINE, PATH, "CurrentBuildNumber").unwrap_or_else(|| "unknown".into());
    match os::util::reg_u32(HKEY_LOCAL_MACHINE, PATH, "UBR") {
        Some(ubr) => format!("{build}.{ubr}"),
        None => build,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticsSnapshot {
    pub version: &'static str,
    pub arch: &'static str,
    pub windows_build: String,
    pub mode: &'static str,
    pub performance_profile: &'static str,
    pub auto_adapt: bool,
    pub d3d11_generation: u64,
    pub d3d11_recoveries: u64,
    pub hook_healthy: bool,
    pub conflict_count: usize,
    pub refusal_count: usize,
    pub working_set_bytes: u64,
    pub handle_count: u32,
    pub shell_config_exists: bool,
    pub island_config_exists: bool,
    pub crash_log_exists: bool,
    pub persistent_safe_mode: bool,
    pub crash_streak_count: usize,
    pub update_check_enabled: bool,
    pub auto_install_enabled: bool,
    pub capabilities: CapabilityMatrix,
}

pub fn capability_counts(matrix: &CapabilityMatrix) -> (usize, usize, usize, usize) {
    let (mut supported, mut limited, mut fallback, mut unavailable) = (0, 0, 0, 0);
    for (_, status) in matrix.iter() {
        match status {
            CapabilityStatus::Supported => supported += 1,
            CapabilityStatus::Limited(_) => limited += 1,
            CapabilityStatus::FallbackSettings(_) => fallback += 1,
            CapabilityStatus::Unavailable(_) => unavailable += 1,
        }
    }
    (supported, limited, fallback, unavailable)
}

pub fn control_label(kind: ControlKind) -> &'static str {
    match kind {
        ControlKind::Wifi => "Wi-Fi",
        ControlKind::Bluetooth => "Bluetooth",
        ControlKind::Brightness => "Brightness",
        ControlKind::Volume => "Volume",
        ControlKind::Mic => "Microphone",
        ControlKind::EnergySaver => "Energy Saver",
        ControlKind::NightLight => "Night Light",
        ControlKind::Nearby => "Nearby Sharing",
        ControlKind::Hotspot => "Mobile Hotspot",
        ControlKind::Airplane => "Airplane Mode",
        ControlKind::LiveCaptions => "Live Captions",
        ControlKind::Cast => "Cast",
        ControlKind::Project => "Project",
        ControlKind::Accessibility => "Accessibility",
    }
}

pub fn format_diagnostics_report(d: &DiagnosticsSnapshot) -> String {
    let (supported, limited, fallback, unavailable) = capability_counts(&d.capabilities);
    let working_mb = d.working_set_bytes as f64 / (1024.0 * 1024.0);
    let caps = ControlKind::ALL
        .iter()
        .map(|k| {
            let s = match d.capabilities.status(*k) {
                CapabilityStatus::Supported => "supported",
                CapabilityStatus::Limited(_) => "limited",
                CapabilityStatus::FallbackSettings(_) => "fallback-settings",
                CapabilityStatus::Unavailable(_) => "unavailable",
            };
            format!("{}:{s}", control_label(*k))
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "product: {} {}\narch: {}\nwindows_build: {}\nmode: {}\nperformance_profile: {} (auto_adapt={})\nd3d11_generation: {}\nd3d11_recoveries: {}\nhook_health: {}\nconflict_count: {}\nrefusal_count: {}\nprocess_working_set_mb: {:.1}\nprocess_handles: {}\ncapability_summary: supported={} limited={} fallback={} unavailable={}\ncapabilities: {}\nshell_config_exists: {}\nisland_config_exists: {}\ncrash_log_exists: {}\npersistent_safe_mode: {}\ncrash_streak_count: {}\nupdate_check_enabled: {}\nauto_install_enabled: {}",
        goat_core::APP,
        d.version,
        d.arch,
        d.windows_build,
        d.mode,
        d.performance_profile,
        d.auto_adapt,
        d.d3d11_generation,
        d.d3d11_recoveries,
        if d.hook_healthy { "healthy" } else { "degraded" },
        d.conflict_count,
        d.refusal_count,
        working_mb,
        d.handle_count,
        supported,
        limited,
        fallback,
        unavailable,
        caps,
        d.shell_config_exists,
        d.island_config_exists,
        d.crash_log_exists,
        d.persistent_safe_mode,
        d.crash_streak_count,
        d.update_check_enabled,
        d.auto_install_enabled,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_second_screen_shows_what_is_on_it() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        st.main = 1;
        for (hwnd, id, monitor) in [(10, "a", 1), (11, "a", 2), (12, "b", 1)] {
            st.wins.push(os::wins::Win { hwnd, title: "x".into(), aumid: id.into(), exe: String::new(), pid: 1, minimized: false, monitor });
            st.owner.insert(hwnd, id.into());
        }
        let task = |id: &str, windows: &[isize], pinned| Task { id: id.into(), windows: windows.to_vec(), pinned };
        st.tasks = vec![task("pin", &[], true), task("a", &[10, 11], false), task("b", &[12], false)];
        let shown = |st: &State, m| st.tasks_on(m).iter().map(|t| format!("{}{}", t.id, t.windows.len())).collect::<Vec<_>>().join(" ");
        let windows = |st: &State, id, m| st.windows_on(id, m).iter().map(|w| w.hwnd).collect::<Vec<_>>();
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "pin0 a2 b1".into()));
        st.cfg.bar.apps_on = AppsOn::MainAndOwn;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "a1".into()));
        assert_eq!((windows(&st, "a", 1), windows(&st, "a", 2)), (vec![10, 11], vec![11]));
        assert_eq!(windows(&st, "b", 2), [12], "better the one elsewhere than a second one");
        st.cfg.bar.apps_on = AppsOn::Own;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a1 b1".into(), "a1".into()));
        // With a single bar nothing may go missing.
        st.cfg.bar.all_screens = false;
        assert_eq!(shown(&st, 1), "pin0 a2 b1");
    }
    #[test]
    fn a_holiday_lasts_all_day() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let d = Date::new(2026, 12, 24);
        st.events = vec![Event { title: "Holiday".into(), place: String::new(), start: d.at(0), end: d.add(2).at(0), all_day: true }];
        for day in [d, d.add(1)] {
            let v = st.agenda(day);
            assert_eq!((v.len(), v[0].0, v[0].1), (1, day.at(0), day.add(1).at(0)));
        }
        assert!(st.agenda(d.add(2)).is_empty());
    }
    #[test]
    fn the_pill_shows_events_of_your_own() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let d = Date::new(2026, 12, 24);
        let own = |title: &str, start| OwnEvent { title: title.into(), start };
        st.now = d.at(14 * 60 + 30);
        st.own = vec![own("Later", d.at(16 * 60)), own("Dentist", d.at(15 * 60))];
        assert_eq!(st.pill(), Pill::Next(d.at(15 * 60), "Dentist".into()));
        st.events = vec![Event { title: "Call".into(), place: String::new(), start: d.at(14 * 60 + 45), end: d.at(15 * 60), all_day: false }];
        assert_eq!(st.pill(), Pill::Next(d.at(14 * 60 + 45), "Call".into()));
        // One without a time is kept at midnight, and does not start then.
        st.now = d.at(23 * 60 + 30);
        st.own = vec![own("Birthday", d.add(1).at(0))];
        assert_eq!(st.next_event(), None);
    }
}
