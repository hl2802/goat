//! Settings. One TOML file; anything missing or wrong falls back to its default.
use crate::color::Color;
use crate::feeds::Town;
use crate::layout::{CornerAction, CornerBinding, CornerPolicy};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

macro_rules! choice {
    ($(#[$m:meta])* $n:ident { $($v:ident),+ }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $n { #[default] $($v),+ }
        impl $n { pub const ALL: &'static [$n] = &[$($n::$v),+]; }
    };
}

choice!(Edge { Bottom, Top });
choice!(
    /// Which open apps the bar of a screen shows, when there is one on every screen. `MainAndOwn`: all of them on the
    /// main one, elsewhere those with a window there. `Own`: on each those with a window there; pins stay on the main one.
    AppsOn { Everywhere, MainAndOwn, Own }
);
choice!(
    /// When the bar leaves by itself.
    Hide { Never, Covered, Always }
);
choice!(
    /// Which limit of an account stands for all of them.
    Number { Fullest, Session, Week }
);
choice!(
    /// What the numbers and rings of the AI limits stand for.
    Count { Left, Used }
);
choice!(
    /// How much of the AI limits the bar shows: only rings, one inside the other, or also words.
    Detail { Rings, Numbers, Names }
);
choice!(
    /// Which news of the agents in T3 Code the pill tells: none, only when one cannot go on alone, or also when one is done.
    Agents { Off, Needed, All }
);
choice!(
    /// Where an AI account is shown.
    Seat { Bar, Panel, Hidden }
);
choice!(
    /// What the disk island tells: the space that is left, or how busy the drive is.
    DiskShows { Free, Activity }
);
choice!(Glass { Live, Wallpaper, Solid });
choice!(Theme { Dark, Light, Auto });
choice!(MotionStyle { Springy, Calm });
choice!(MotionSpeed { Normal, Relaxed, Snappy });
choice!(Clock { Auto, H24, H12 });
choice!(Units { Celsius, Fahrenheit });
choice!(Size { Normal, Small, Large, Larger });
choice!(Engine { Google, DuckDuckGo, Bing, Brave });
choice!(CornerActionCfg { Off, ShowDesktop, Launcher, Controls, MissionControl });

impl CornerActionCfg {
    pub const fn to_action(self) -> CornerAction {
        match self {
            Self::Off => CornerAction::Off,
            Self::ShowDesktop => CornerAction::ShowDesktop,
            Self::Launcher => CornerAction::Launcher,
            Self::Controls => CornerAction::Controls,
            Self::MissionControl => CornerAction::MissionControl,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CornerBindingCfg {
    pub click: CornerActionCfg,
    pub hover: CornerActionCfg,
}

impl CornerBindingCfg {
    pub const fn to_binding(self) -> CornerBinding {
        CornerBinding { click: self.click.to_action(), hover: self.hover.to_action() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CornersCfg {
    pub top_left: CornerBindingCfg,
    pub top_right: CornerBindingCfg,
    pub bottom_left: CornerBindingCfg,
    pub bottom_right: CornerBindingCfg,
    pub hover_enabled: bool,
    pub dwell_ms: u64,
    pub cooldown_ms: u64,
    pub hit_size_dip: u32,
}

impl Default for CornersCfg {
    fn default() -> Self {
        Self {
            top_left: CornerBindingCfg { click: CornerActionCfg::Off, hover: CornerActionCfg::Off },
            top_right: CornerBindingCfg { click: CornerActionCfg::Off, hover: CornerActionCfg::Off },
            bottom_left: CornerBindingCfg { click: CornerActionCfg::Off, hover: CornerActionCfg::Off },
            bottom_right: CornerBindingCfg { click: CornerActionCfg::ShowDesktop, hover: CornerActionCfg::Off },
            hover_enabled: false,
            dwell_ms: 450,
            cooldown_ms: 800,
            hit_size_dip: 8,
        }
    }
}

impl CornersCfg {
    pub fn to_policy(&self) -> CornerPolicy {
        CornerPolicy {
            top_left: self.top_left.to_binding(),
            top_right: self.top_right.to_binding(),
            bottom_left: self.bottom_left.to_binding(),
            bottom_right: self.bottom_right.to_binding(),
            hover_enabled: self.hover_enabled,
            dwell_ms: self.dwell_ms.clamp(0, 3000),
            cooldown_ms: self.cooldown_ms.clamp(0, 5000),
            hit_size_dip: self.hit_size_dip.clamp(2, 32),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PerformanceProfile {
    Eco,
    #[default]
    Balanced,
    Performance,
    Gaming,
    Presentation,
}

impl PerformanceProfile {
    pub const ALL: &'static [PerformanceProfile] = &[
        PerformanceProfile::Eco,
        PerformanceProfile::Balanced,
        PerformanceProfile::Performance,
        PerformanceProfile::Gaming,
        PerformanceProfile::Presentation,
    ];
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PerformanceCfg {
    pub profile: PerformanceProfile,
    pub auto_adapt: bool,
}

impl Default for PerformanceCfg {
    fn default() -> Self {
        Self { profile: PerformanceProfile::Balanced, auto_adapt: true }
    }
}

/// Resolves the active [`PerformanceProfile`] from user configuration and runtime context.
pub const fn effective_profile(
    configured: PerformanceProfile,
    auto_adapt: bool,
    on_battery_saver: bool,
    fullscreen_game: bool,
    presentation_focus: bool,
) -> PerformanceProfile {
    if !auto_adapt {
        return configured;
    }
    if fullscreen_game {
        PerformanceProfile::Gaming
    } else if presentation_focus {
        PerformanceProfile::Presentation
    } else if on_battery_saver {
        PerformanceProfile::Eco
    } else {
        configured
    }
}

/// Runtime resource budget derived from an effective [`PerformanceProfile`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AdaptiveBudget {
    pub profile: PerformanceProfile,
    /// Stats sampler interval (ms) when bar islands are visible.
    pub stats_interval_ms: u64,
    /// Stats sampler interval (ms) when a stats widget is open.
    pub stats_widget_interval_ms: u64,
    /// Delay (ms) after closing a panel before trimming GPU/D2D memory.
    pub trim_delay_ms: u64,
    /// Whether to trim GPU/D2D surfaces aggressively on hide/idle.
    pub aggressive_trim: bool,
    /// Maximum cached icon/thumbnail entries retained in memory.
    pub thumbnail_cache_cap: usize,
    /// Forces reduced-motion transitions for this profile.
    pub reduced_motion: bool,
    /// Prefers solid backdrop fallback instead of live blur for power/latency savings.
    pub blur_fallback: bool,
}

impl AdaptiveBudget {
    pub const fn for_profile(profile: PerformanceProfile) -> Self {
        match profile {
            PerformanceProfile::Eco => Self {
                profile,
                stats_interval_ms: 4000,
                stats_widget_interval_ms: 2000,
                trim_delay_ms: 1500,
                aggressive_trim: true,
                thumbnail_cache_cap: 150,
                reduced_motion: true,
                blur_fallback: true,
            },
            PerformanceProfile::Balanced => Self {
                profile,
                stats_interval_ms: 2000,
                stats_widget_interval_ms: 1000,
                trim_delay_ms: 5000,
                aggressive_trim: false,
                thumbnail_cache_cap: 500,
                reduced_motion: false,
                blur_fallback: false,
            },
            PerformanceProfile::Performance => Self {
                profile,
                stats_interval_ms: 1000,
                stats_widget_interval_ms: 500,
                trim_delay_ms: 15_000,
                aggressive_trim: false,
                thumbnail_cache_cap: 800,
                reduced_motion: false,
                blur_fallback: false,
            },
            PerformanceProfile::Gaming => Self {
                profile,
                stats_interval_ms: 5000,
                stats_widget_interval_ms: 2500,
                trim_delay_ms: 500,
                aggressive_trim: true,
                thumbnail_cache_cap: 100,
                reduced_motion: true,
                blur_fallback: true,
            },
            PerformanceProfile::Presentation => Self {
                profile,
                stats_interval_ms: 3000,
                stats_widget_interval_ms: 1500,
                trim_delay_ms: 3000,
                aggressive_trim: false,
                thumbnail_cache_cap: 300,
                reduced_motion: true,
                blur_fallback: false,
            },
        }
    }
}

impl Size {
    pub fn factor(self) -> f32 {
        match self {
            Size::Small => 0.88,
            Size::Normal => 1.0,
            Size::Large => 1.14,
            Size::Larger => 1.3,
        }
    }
}

impl Engine {
    pub fn url(self, q: &str) -> String {
        let base = match self {
            Engine::Google => "https://www.google.com/search?q=",
            Engine::DuckDuckGo => "https://duckduckgo.com/?q=",
            Engine::Bing => "https://www.bing.com/search?q=",
            Engine::Brave => "https://search.brave.com/search?q=",
        };
        format!("{base}{}", crate::search::encode(q))
    }
    pub fn name(self) -> &'static str {
        match self {
            Engine::Google => "Google",
            Engine::DuckDuckGo => "DuckDuckGo",
            Engine::Bing => "Bing",
            Engine::Brave => "Brave",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Island {
    Status,
    Pill,
    Apps,
    Memory,
    Cpu,
    Disk,
    Network,
    Ai,
    Github,
    ScreenTime,
    Wallpaper,
    Tray,
    ShowDesktop,
}

impl Island {
    pub const ALL: &'static [Island] = &[
        Island::Status,
        Island::Pill,
        Island::Apps,
        Island::Memory,
        Island::Cpu,
        Island::Disk,
        Island::Network,
        Island::Ai,
        Island::Github,
        Island::ScreenTime,
        Island::Wallpaper,
        Island::Tray,
        Island::ShowDesktop,
    ];
    /// The pill and the apps are the bar itself; the rest can be switched off.
    pub fn fixed(self) -> bool {
        matches!(self, Island::Pill | Island::Apps | Island::Status)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub look: Look,
    pub bar: Bar,
    pub home: Home,
    pub weather: WeatherCfg,
    pub search: SearchCfg,
    pub alerts: Alerts,
    pub games: Games,
    pub feeds: Feeds,
    pub ai: Ai,
    pub performance: PerformanceCfg,
    #[serde(default)]
    pub corners: CornersCfg,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    /// `auto`, or the code of one of the languages in `i18n`.
    pub language: String,
    pub name: String,
    pub size: Size,
    pub replace_taskbar: bool,
    pub win_key: bool,
    pub alt_tab: bool,
    pub media_keys: bool,
    /// Win+V opens our list of copied things.
    pub clips_key: bool,
    pub clock: Clock,
    pub week_starts_monday: bool,
    pub welcomed: bool,
    /// Ask GitHub for new versions.
    pub updates: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: Theme,
    pub glass: Glass,
    /// 0.3 (clear) – 0.95 (nearly solid).
    pub tint: f32,
    /// `#rrggbb`; empty follows the wallpaper.
    pub accent: String,
    pub font: String,
    pub style: MotionStyle,
    pub speed: MotionSpeed,
    pub marquee: bool,
    pub album_colour: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub edge: Edge,
    pub order: Vec<Island>,
    pub all_screens: bool,
    /// Only with a bar on every screen.
    pub apps_on: AppsOn,
    /// Open panels beside the bar without moving its islands.
    pub floating_panels: bool,
    pub hide: Hide,
    /// Only while the bar never hides.
    pub reserve_space: bool,
    /// App icon size in device-independent pixels.
    pub icon_size: f32,
    pub magnify: bool,
    pub middle_click_closes: bool,
    pub labels: bool,
    pub disk: DiskShows,
    /// App ids. `None` until the first change: then the taskbar's own pins are used.
    pub pins: Option<Vec<String>>,
    pub hidden_apps: Vec<String>,
    pub icons: BTreeMap<String, String>,
    pub start_pins: Option<Vec<String>>,
    /// Persistent notification icon identities, in the order they were pinned.
    pub tray_pins: Vec<String>,
}

impl Bar {
    pub fn toggle_tray_pin(&mut self, key: &str) {
        if self.tray_pins.iter().any(|k| k == key) {
            self.tray_pins.retain(|k| k != key);
        } else {
            self.tray_pins.push(key.to_owned());
            if !self.order.contains(&Island::Tray) {
                let at = self.order.iter().position(|i| *i == Island::Status).unwrap_or(0);
                self.order.insert(at, Island::Tray);
            }
        }
    }
}

impl Bar {
    pub const ICON_SIZE_MIN: f32 = 16.0;
    pub const ICON_SIZE_MAX: f32 = 32.0;
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub media: bool,
    pub timer: bool,
    pub stash: bool,
    pub todo: bool,
    pub notifications: bool,
    pub calendar: bool,
    pub focus_minutes: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherCfg {
    pub town: Option<Town>,
    pub units: Units,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchCfg {
    pub engine: Engine,
    pub files: bool,
    pub recent: bool,
    /// Every app below the pins in Start; without it the search still finds them.
    pub all_apps: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub do_not_disturb: bool,
    pub in_pill: bool,
    pub codes: bool,
    pub seconds: u32,
    pub agents: Agents,
    /// Screenshots wait in the pill for a moment, to be dragged somewhere.
    pub shots: bool,
    pub muted: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    pub step_aside: bool,
    pub exes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feeds {
    pub github: String,
    pub calendars: Vec<String>,
    pub clipboard: bool,
    pub screen_time: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ai {
    /// Read what T3 Code knows.
    pub t3: bool,
    /// Read what the Claude app and Claude Code tell.
    pub claude: bool,
    pub codex: bool,
    /// Files and https addresses with numbers of one's own.
    pub sources: Vec<String>,
    pub number: Number,
    pub count: Count,
    pub detail: Detail,
    pub warn: bool,
    /// By account. For the others see `usage::seats`.
    pub accounts: BTreeMap<String, Seat>,
}

impl Default for General {
    fn default() -> Self {
        Self {
            language: crate::i18n::AUTO.into(),
            name: String::new(),
            size: Size::Normal,
            replace_taskbar: false,
            win_key: true,
            alt_tab: false,
            media_keys: true,
            clips_key: true,
            clock: Clock::Auto,
            week_starts_monday: true,
            welcomed: false,
            updates: true,
        }
    }
}
impl Default for Look {
    fn default() -> Self {
        Self {
            theme: Theme::Auto,
            glass: Glass::Live,
            tint: 0.62,
            accent: String::new(),
            font: String::new(),
            style: MotionStyle::Springy,
            speed: MotionSpeed::Normal,
            marquee: true,
            album_colour: true,
        }
    }
}
impl Default for Bar {
    fn default() -> Self {
        use Island::*;
        Self {
            edge: Edge::Bottom,
            order: vec![Disk, Memory, Cpu, Status, Pill, Apps, Ai],
            all_screens: true,
            apps_on: AppsOn::Everywhere,
            floating_panels: false,
            hide: Hide::Never,
            reserve_space: true,
            icon_size: 26.0,
            magnify: true,
            middle_click_closes: false,
            labels: true,
            disk: DiskShows::Free,
            pins: None,
            hidden_apps: vec![],
            icons: BTreeMap::new(),
            start_pins: None,
            tray_pins: vec![],
        }
    }
}
impl Default for Home {
    fn default() -> Self {
        Self { media: true, timer: true, stash: true, todo: true, notifications: true, calendar: true, focus_minutes: 25 }
    }
}
impl Default for WeatherCfg {
    fn default() -> Self {
        Self { town: None, units: Units::Celsius }
    }
}
impl Default for SearchCfg {
    fn default() -> Self {
        Self { engine: Engine::Google, files: true, recent: true, all_apps: true }
    }
}
impl Default for Alerts {
    fn default() -> Self {
        Self { do_not_disturb: false, in_pill: true, codes: true, seconds: 6, agents: Agents::Off, shots: true, muted: vec![] }
    }
}
impl Default for Games {
    fn default() -> Self {
        Self { step_aside: true, exes: vec![] }
    }
}
impl Default for Feeds {
    fn default() -> Self {
        Self { github: String::new(), calendars: vec![], clipboard: true, screen_time: true }
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self { t3: false, claude: false, codex: false, sources: vec![], number: Number::Fullest, count: Count::Left, detail: Detail::Rings, warn: true, accounts: BTreeMap::new() }
    }
}
impl Ai {
    /// What to show for a limit of which this share, 0–1, is used.
    pub fn shown(&self, used: f32) -> f32 {
        match self.count {
            Count::Left => 1.0 - used,
            Count::Used => used,
        }
    }
}
impl Config {
    /// One bad value must not throw away the whole file, so each section is read on its own.
    pub fn parse(text: &str) -> Config {
        let Ok(t) = text.parse::<toml::Table>() else { return Config::default() };
        fn section<T: for<'a> Deserialize<'a> + Default + Serialize>(t: &toml::Table, k: &str) -> T {
            let Some(v) = t.get(k) else { return T::default() };
            if let Ok(x) = v.clone().try_into() {
                return x;
            }
            // Drop the keys that do not parse, keep the rest.
            let mut good = toml::Table::new();
            for (key, val) in v.as_table().into_iter().flatten() {
                let mut one = toml::Table::new();
                one.insert(key.clone(), val.clone());
                if toml::Value::Table(one).try_into::<T>().is_ok() {
                    good.insert(key.clone(), val.clone());
                }
            }
            toml::Value::Table(good).try_into().unwrap_or_default()
        }
        let mut c = Config {
            general: section(&t, "general"),
            look: section(&t, "look"),
            bar: section(&t, "bar"),
            home: section(&t, "home"),
            weather: section(&t, "weather"),
            search: section(&t, "search"),
            alerts: section(&t, "alerts"),
            games: section(&t, "games"),
            feeds: section(&t, "feeds"),
            ai: section(&t, "ai"),
            performance: section(&t, "performance"),
            corners: section(&t, "corners"),
        };
        c.repair();
        c
    }
    /// Does anything need the notifications of other programs? If not, nobody reads them.
    pub fn reads_notifications(&self) -> bool {
        self.home.notifications || self.alerts.in_pill || self.alerts.codes
    }
    pub fn repair(&mut self) {
        // A language this version does not have, from a newer one or a typo, follows the system.
        if crate::i18n::find(&self.general.language).is_none() {
            self.general.language = crate::i18n::AUTO.into();
        }
        let mut seen = std::collections::HashSet::new();
        self.bar.order.retain(|i| seen.insert(*i));
        for (must, at) in [(Island::Pill, self.bar.order.len() / 2), (Island::Status, 0), (Island::Apps, usize::MAX)] {
            if !self.bar.order.contains(&must) {
                self.bar.order.insert(at.min(self.bar.order.len()), must);
            }
        }
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.3, 0.95) } else { 0.62 };
        self.bar.icon_size = if self.bar.icon_size.is_finite() { self.bar.icon_size.clamp(Bar::ICON_SIZE_MIN, Bar::ICON_SIZE_MAX).round() } else { 26.0 };
        if !matches!(self.look.accent.as_str(), "" | "windows") && Color::parse(&self.look.accent).is_none() {
            self.look.accent.clear();
        }
        self.alerts.seconds = self.alerts.seconds.clamp(2, 60);
        self.home.focus_minutes = self.home.focus_minutes.clamp(1, 240);
        self.corners.dwell_ms = self.corners.dwell_ms.clamp(0, 3000);
        self.corners.cooldown_ms = self.corners.cooldown_ms.clamp(0, 5000);
        self.corners.hit_size_dip = self.corners.hit_size_dip.clamp(2, 32);
    }
    pub fn load(path: &Path) -> Config {
        let Some(t) = crate::store::read(path) else { return Config::default() };
        if t.parse::<toml::Table>().is_err() {
            // A slip made by hand would otherwise be lost for good with the next change.
            let _ = std::fs::copy(path, path.with_extension("broken.toml"));
        }
        Config::parse(&t)
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::store::write_atomic(path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn middle_click_keeps_the_old_default_and_remembers_the_choice() {
        let mut c = Config::parse("[bar]\nmagnify = false");
        assert!(!c.bar.middle_click_closes);
        c.bar.middle_click_closes = true;
        let saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert!(saved.bar.middle_click_closes);
        assert!(!saved.bar.magnify);
    }

    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.bar.icons.insert("app".into(), "C:\\x.png".into());
        c.weather.town = Some(Town { name: "Łódź".into(), region: "PL".into(), lat: 51.7, lon: 19.4 });
        c.bar.pins = Some(vec!["a".into()]);
        assert!(!Config::parse("[bar]\nall_screens = false").bar.floating_panels);
        c.bar.floating_panels = true;
        assert!(!c.bar.order.contains(&Island::ShowDesktop));
        c.bar.order.push(Island::ShowDesktop);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }

    #[test]
    fn tray_pins_keep_their_order_and_their_place_on_the_bar() {
        let mut c = Config::parse("[bar]\norder = [\"status\", \"pill\", \"apps\"]");
        assert!(c.bar.tray_pins.is_empty() && !c.bar.order.contains(&Island::Tray));
        c.bar.toggle_tray_pin("app:chat:1");
        c.bar.toggle_tray_pin("guid:2222");
        assert_eq!(c.bar.tray_pins, ["app:chat:1", "guid:2222"]);
        assert!(c.bar.order.windows(2).any(|pair| pair == [Island::Tray, Island::Status]));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.tray_pins, ["guid:2222"]);
        c.bar.order.rotate_left(1);
        c.bar.toggle_tray_pin("guid:2222");
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.order.last(), Some(&Island::Tray));
        assert_eq!(c.bar.order.iter().filter(|i| **i == Island::Tray).count(), 1);
    }
    #[test]
    fn languages_round_trip() {
        for lang in ["auto", "en", "pl", "ru"] {
            let c = Config::parse(&format!("[general]\nlanguage = \"{lang}\"\n"));
            assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
            assert_eq!(c.general.language, lang);
        }
        assert_eq!(Config::parse("[general]\nlanguage = \"unknown\"\n").general.language, "auto");
    }
    #[test]
    fn one_bad_value_costs_one_value() {
        let c = Config::parse("[look]\ntint = \"lots\"\nglass = \"solid\"\n[general]\nname = \"Ola\"\nsize = \"gigantic\"\n[bar]\norder = [\"cpu\", \"cpu\"]\n");
        assert_eq!((c.look.glass, c.look.tint, c.general.name.as_str(), c.general.size), (Glass::Solid, 0.62, "Ola", Size::Normal));
        for must in [Island::Pill, Island::Apps, Island::Status] {
            assert_eq!(c.bar.order.iter().filter(|i| **i == must).count(), 1);
        }
        assert_eq!(Config::parse("not toml ["), Config::default());
    }
    #[test]
    fn limits_count_down_unless_told_otherwise() {
        let ai = |s: &str| Config::parse(s).ai;
        assert_eq!((ai("").shown(0.25), ai("[ai]\ncount = \"used\"\n").shown(0.25)), (0.75, 0.25));
    }
    #[test]
    fn a_broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("goat-{}.toml", std::process::id()));
        std::fs::write(&p, "[look\ntint = 0.5").unwrap();
        assert_eq!(Config::load(&p), Config::default());
        let copy = p.with_extension("broken.toml");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "[look\ntint = 0.5");
        let _ = (std::fs::remove_file(p), std::fs::remove_file(copy));
    }
    #[test]
    fn values_are_clamped() {
        let c = Config::parse("[look]\ntint = 9.0\naccent = \"red\"\n[alerts]\nseconds = 0\n");
        assert_eq!((c.look.tint, c.look.accent.as_str(), c.alerts.seconds), (0.95, "", 2));
        assert_eq!(Config::parse("[look]\naccent = \"windows\"\n").look.accent, "windows");
    }
    #[test]
    fn new_user_defaults_opt_out_of_alt_tab_and_ai_while_preserving_saved_overrides() {
        let def = Config::default();
        assert!(!def.general.alt_tab);
        assert!(!def.general.replace_taskbar);
        assert!(!def.ai.t3);
        assert!(!def.ai.claude);
        assert!(!def.ai.codex);
        assert_eq!(def.alerts.agents, Agents::Off);

        let saved = Config::parse("[general]\nalt_tab = true\n[ai]\nt3 = true\nclaude = true\ncodex = true\n[alerts]\nagents = \"needed\"\n");
        assert!(saved.general.alt_tab);
        assert!(saved.ai.t3);
        assert!(saved.ai.claude);
        assert!(saved.ai.codex);
        assert_eq!(saved.alerts.agents, Agents::Needed);
    }

    #[test]
    fn performance_profile_and_screen_time_are_backward_compatible() {
        let legacy = Config::parse("[general]\nreplace_taskbar = false\n");
        assert_eq!(legacy.performance.profile, PerformanceProfile::Balanced);
        assert!(legacy.performance.auto_adapt);
        assert!(legacy.feeds.screen_time);

        for profile in PerformanceProfile::ALL {
            let mut c = Config::default();
            c.performance.profile = *profile;
            c.performance.auto_adapt = false;
            c.feeds.screen_time = false;
            let round = Config::parse(&toml::to_string_pretty(&c).unwrap());
            assert_eq!(round.performance, c.performance);
            assert!(!round.feeds.screen_time);
        }
    }

    #[test]
    fn effective_profile_and_adaptive_budget_honor_triggers_and_manual_override() {
        assert_eq!(effective_profile(PerformanceProfile::Balanced, true, false, false, false), PerformanceProfile::Balanced);
        assert_eq!(effective_profile(PerformanceProfile::Balanced, true, true, false, false), PerformanceProfile::Eco);
        assert_eq!(effective_profile(PerformanceProfile::Balanced, true, false, false, true), PerformanceProfile::Presentation);
        assert_eq!(effective_profile(PerformanceProfile::Balanced, true, true, true, true), PerformanceProfile::Gaming);
        assert_eq!(effective_profile(PerformanceProfile::Performance, false, true, true, true), PerformanceProfile::Performance);

        let eco = AdaptiveBudget::for_profile(PerformanceProfile::Eco);
        let bal = AdaptiveBudget::for_profile(PerformanceProfile::Balanced);
        let perf = AdaptiveBudget::for_profile(PerformanceProfile::Performance);
        let gaming = AdaptiveBudget::for_profile(PerformanceProfile::Gaming);
        let pres = AdaptiveBudget::for_profile(PerformanceProfile::Presentation);

        assert!(eco.reduced_motion && eco.blur_fallback && eco.aggressive_trim);
        assert!(gaming.reduced_motion && gaming.blur_fallback && gaming.aggressive_trim);
        assert!(pres.reduced_motion && !pres.blur_fallback);
        assert!(!bal.reduced_motion && !bal.blur_fallback);
        assert!(perf.stats_interval_ms < bal.stats_interval_ms);
        assert!(bal.stats_interval_ms < eco.stats_interval_ms);
        assert!(perf.thumbnail_cache_cap > bal.thumbnail_cache_cap);
        assert!(eco.thumbnail_cache_cap < bal.thumbnail_cache_cap);
        assert!(gaming.thumbnail_cache_cap <= eco.thumbnail_cache_cap);
    }

    #[test]
    fn corners_cfg_round_trips_clamps_and_keeps_legacy_defaults() {
        // Legacy TOML without [corners] preserves CornersCfg::default() and all opt-out defaults.
        let legacy = Config::parse("[general]\nname = \"Ada\"\n");
        assert_eq!(legacy.corners, CornersCfg::default());
        assert_eq!(legacy.corners.to_policy(), CornerPolicy::default());
        assert!(!legacy.general.replace_taskbar);
        assert!(!legacy.general.alt_tab);
        assert!(!legacy.ai.t3 && !legacy.ai.claude && !legacy.ai.codex);

        let mut c = Config::default();
        c.corners.top_left = CornerBindingCfg { click: CornerActionCfg::Launcher, hover: CornerActionCfg::MissionControl };
        c.corners.top_right = CornerBindingCfg { click: CornerActionCfg::Controls, hover: CornerActionCfg::Off };
        c.corners.bottom_left = CornerBindingCfg { click: CornerActionCfg::Off, hover: CornerActionCfg::ShowDesktop };
        c.corners.hover_enabled = true;
        c.corners.dwell_ms = 600;
        c.corners.cooldown_ms = 1200;
        c.corners.hit_size_dip = 12;

        let serialized = toml::to_string_pretty(&c).unwrap();
        assert!(serialized.contains("click = \"launcher\""));
        assert!(serialized.contains("hover = \"mission-control\""));
        assert!(serialized.contains("click = \"show-desktop\""));
        let round = Config::parse(&serialized);
        assert_eq!(round.corners, c.corners);
        assert_eq!(round.corners.to_policy().top_left.hover, CornerAction::MissionControl);

        // Out-of-range timing and hit size values are clamped during repair(),
        // and one invalid field/subtable only drops that entry.
        let clamped = Config::parse(
            "[corners]\ndwell_ms = 99999\ncooldown_ms = 12345\nhit_size_dip = 1\nhover_enabled = \"bad\"\n[corners.top_left]\nclick = \"launcher\"\nhover = \"controls\"\n[corners.top_right]\nclick = \"unknown-action\"\n",
        );
        assert_eq!(clamped.corners.dwell_ms, 3000);
        assert_eq!(clamped.corners.cooldown_ms, 5000);
        assert_eq!(clamped.corners.hit_size_dip, 2);
        assert!(!clamped.corners.hover_enabled);
        assert_eq!(clamped.corners.top_left.click, CornerActionCfg::Launcher);
        assert_eq!(clamped.corners.top_left.hover, CornerActionCfg::Controls);
        assert_eq!(clamped.corners.top_right, CornerBindingCfg::default());

        let clamped_high = Config::parse("[corners]\nhit_size_dip = 256\n");
        assert_eq!(clamped_high.corners.hit_size_dip, 32);
    }
}
