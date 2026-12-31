//! Settings. Each page is a list of rows; every change applies at once.
use super::bar::{limit, utc};
use super::welcome::mark;
use crate::state::*;
use crate::ui::*;
use goat_core::config::*;
use goat_core::i18n::{plural, tr};
use goat_core::release::Version;
use goat_core::support::{CapabilityStatus, ControlKind};
use goat_core::usage::seats;
use goat_core::{rect, Rect};
use std::rc::Rc;

pub const W: f32 = 880.0;
pub const H: f32 = 620.0;
const NAV: f32 = 216.0;
const ROW_PAD: f32 = 16.0;
const ROW_RADIUS: f32 = 14.0;

fn page(p: Page) -> (char, &'static str) {
    match p {
        Page::General => (g::SETTINGS, tr("General")),
        Page::Look => (g::BRUSH, tr("Appearance")),
        Page::Bar => (g::APPS, tr("Bar")),
        Page::Island => (g::FOCUS, "Dynamic Island"),
        Page::Home => (g::HOME, tr("Home panel")),
        Page::Search => (g::SEARCH, tr("Start and search")),
        Page::Alerts => (g::BELL, tr("Notifications")),
        Page::Keys => (g::KEYBOARD, tr("Shortcuts")),
        Page::Ai => (g::BOLT, tr("AI limits")),
        Page::Feeds => (g::GLOBE, tr("Weather and accounts")),
        Page::Privacy => (g::SHIELD, tr("Privacy")),
        Page::Diagnostics => (g::SPEED, tr("Diagnostics")),
        Page::About => (g::INFO, tr("About")),
    }
}

pub fn draw(ui: &mut Ui, p: Page) {
    let c = ui.c;
    let mut a = ui.p.area();
    let mut nav = a.cut_left(NAV).inset(12.0, 14.0);
    let mut top = nav.cut_top(46.0);
    top.cut_left(8.0);
    mark(ui, top.cut_left(22.0).center(20.0, 20.0));
    top.cut_left(10.0);
    ui.text(goat_core::APP, top, 15.0, 600, c.text);
    nav.cut_top(6.0);
    for x in Page::ALL {
        let r = nav.cut_top(36.0).inset(0.0, 1.5);
        let on = x == p;
        let (gl, name) = page(x);
        if on {
            ui.out.ring = Some((r, 12.0));
        }
        ui.spot(r, name, 12.0, Act::Open(What::Settings(x))).role = Role::Radio(on);
        let mut q = r.inset(11.0, 0.0);
        ui.p.icon(gl, q.cut_left(18.0), 15.0, if on { c.accent } else { c.dim });
        q.cut_left(11.0);
        ui.text(name, q, 13.0, if on { 600 } else { 400 }, c.text);
        if x == Page::About && ui.st.update.newer().is_some() {
            ui.p.circle(r.right() - 14.0, r.cy(), 3.5, c.accent);
        }
    }
    ui.p.fill(rect(a.x, a.y + 16.0, 1.0, a.h - 32.0), 0.0, c.line);
    let mut a = a.inset(26.0, 16.0);
    let mut head = a.cut_top(42.0);
    ui.icon_button(head.cut_right(34.0).center(32.0, 32.0), g::CLOSE, tr("Close"), Act::Close);
    if p == Page::Island && ui.st.island_section != IslandSection::Overview {
        ui.icon_button(head.cut_left(34.0).center(32.0, 32.0), g::BACK, tr("Back"), Act::IslandSection(IslandSection::Overview));
        head.cut_left(6.0);
    }
    let heading = if p == Page::Island {
        island_section_title(ui.st.island_section)
    } else {
        page(p).1
    };
    ui.text(heading, head, 20.0, 600, c.text);
    a.cut_top(8.0);
    // Measure the page by laying it out without painting.
    let h = {
        let mut l = List { ui, a: rect(0.0, 0.0, a.w, 1e5), dry: true };
        rows(&mut l, p);
        1e5 - l.a.h
    };
    ui.out.body = Some((a, h + 12.0));
}

pub fn body(ui: &mut Ui, p: Page) {
    let a = ui.p.area();
    rows(&mut List { ui, a, dry: false }, p);
}

struct List<'u, 'a, 'p> {
    ui: &'u mut Ui<'a, 'p>,
    a: Rect,
    dry: bool,
}

type Pick<'x> = (&'x str, bool, Change);

impl List<'_, '_, '_> {
    fn section(&mut self, s: &str) {
        self.a.cut_top(8.0);
        let r = self.a.cut_top(28.0);
        if !self.dry {
            self.ui.text(s, r.inset(4.0, 0.0), 12.5, 600, self.ui.c.dim);
        }
    }
    /// Inline controls use the padded content area. A switch uses the entire card.
    fn row(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        self.card(title, sub, ctl).map(|r| r.inset(ROW_PAD, 0.0))
    }
    fn card(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        let r = self.a.cut_top(if sub.is_empty() { 50.0 } else { 62.0 }).inset(0.0, 3.0);
        if self.dry {
            return None;
        }
        let c = self.ui.c;
        self.ui.p.fill(r, ROW_RADIUS, c.card);
        let q = r.inset(ROW_PAD, 0.0);
        let w = q.w - ctl - 14.0;
        if sub.is_empty() {
            self.ui.text(title, rect(q.x, q.y, w, q.h), 13.5, 400, c.text);
        } else {
            self.ui.text(title, rect(q.x, q.y + 9.0, w, 20.0), 13.5, 400, c.text);
            self.ui.text(sub, rect(q.x, q.y + 29.0, w, 18.0), 12.0, 400, c.faint);
        }
        Some(r)
    }
    fn toggle(&mut self, title: &str, sub: &str, on: bool, f: fn(&mut Config)) {
        self.switch(title, sub, on, Act::Set(Rc::new(f)));
    }
    fn switch(&mut self, title: &str, sub: &str, on: bool, act: Act) {
        if let Some(r) = self.card(title, sub, 44.0) {
            self.ui.toggle(r, ROW_PAD, ROW_RADIUS, on, title, act);
        }
    }
    fn pick(&mut self, title: &str, sub: &str, items: &[Pick]) {
        self.choose(title, sub, &items.iter().map(|(l, on, f)| (l.to_string(), *on, Act::Set(f.clone()))).collect::<Vec<_>>());
    }
    fn pick_wide(&mut self, title: &str, sub: &str, items: &[Pick]) {
        let h = if sub.is_empty() { 94.0 } else { 108.0 };
        let r = self.a.cut_top(h).inset(0.0, 3.0);
        if self.dry {
            return;
        }
        let c = self.ui.c;
        self.ui.p.fill(r, ROW_RADIUS, c.card);
        let q = r.inset(ROW_PAD, 0.0);
        if sub.is_empty() {
            self.ui.text(title, rect(q.x, q.y + 12.0, q.w, 20.0), 13.5, 400, c.text);
        } else {
            self.ui.text(title, rect(q.x, q.y + 10.0, q.w, 20.0), 13.5, 400, c.text);
            self.ui.text(sub, rect(q.x, q.y + 30.0, q.w, 18.0), 12.0, 400, c.faint);
        }
        let seg_rect = rect(q.x, r.bottom() - 44.0, q.w, 34.0);
        let from = self.ui.out.spots.len();
        let seg_items: Vec<_> = items.iter().map(|(l, on, f)| (l.to_string(), *on, Act::Set(f.clone()))).collect();
        self.ui.segments(seg_rect, &seg_items);
        self.ui.out.spots[from..].iter_mut().for_each(|s| s.detail = title.into());
    }
    fn choose(&mut self, title: &str, sub: &str, items: &[(String, bool, Act)]) {
        let w = items.iter().map(|i| self.ui.p.measure(&i.0, 12.5, 600)).fold(0.0, f32::max) + 26.0;
        let w = (w * items.len() as f32).min((self.a.w - 2.0 * ROW_PAD) * 0.62);
        let Some(q) = self.row(title, sub, w) else { return };
        let r = rect(q.right() - w, q.cy() - 17.0, w, 34.0);
        let from = self.ui.out.spots.len();
        self.ui.segments(r, items);
        // Whoever cannot see the row hears which one it is.
        self.ui.out.spots[from..].iter_mut().for_each(|s| s.detail = title.into());
    }
    /// A choice among many, which opens as a menu under the pointer.
    fn select(&mut self, title: &str, sub: &str, label: &str, widest: f32, menu: Menu) {
        let w = (widest + 52.0).min((self.a.w - 2.0 * ROW_PAD) * 0.5);
        let Some(q) = self.row(title, sub, w) else { return };
        let r = rect(q.right() - w, q.cy() - 16.0, w, 32.0);
        self.ui.p.icon(g::DOWN, rect(r.right() - 30.0, r.y, 20.0, r.h), 12.0, self.ui.c.dim);
        self.ui.button(r.inset(0.0, 0.0), None, label, Kind::Normal, Act::Open(What::Menu(menu))).detail = title.into();
    }
    fn button(&mut self, title: &str, sub: &str, label: &str, act: Act) {
        let w = self.ui.p.measure(label, 13.0, 600) + 32.0;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.button(rect(q.right() - w, q.cy() - 16.0, w, 32.0), None, label, Kind::Normal, act).detail =
                [title, sub].iter().filter(|s| !s.is_empty()).map(|s| s.to_string()).collect::<Vec<_>>().join(", ");
        }
    }
    fn field(&mut self, title: &str, sub: &str, f: Field, hint: &str) {
        let w = (self.a.w - 2.0 * ROW_PAD) * 0.36;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.field(rect(q.right() - w, q.cy() - 17.0, w, 34.0), f, hint, None, 13.0);
            if let Some(s) = self.ui.out.spots.last_mut() {
                s.detail = title.into();
            }
        }
    }
    fn note(&mut self, s: &str) {
        let w = self.a.w - 8.0;
        let h = self.ui.p.shared().measure(s, 12.5, 400, Some(w)).1;
        let r = self.a.cut_top(h + 12.0);
        if !self.dry {
            self.ui.para(s, rect(r.x + 4.0, r.y + 4.0, w, h), 12.5, self.ui.c.dim);
        }
    }
    fn diagnostic(&mut self, name: &str, value: &str, ok: Option<bool>) {
        let r = self.a.cut_top(44.0).inset(0.0, 2.5);
        if !self.dry {
            self.ui.diagnostic_row(r, name, value, ok);
        }
    }
    fn capability(&mut self, kind: ControlKind, status: CapabilityStatus) {
        let label = control_label(kind);
        let badge_text = match status {
            CapabilityStatus::Supported => tr("Supported"),
            CapabilityStatus::Limited(_) => tr("Limited"),
            CapabilityStatus::FallbackSettings(_) => tr("Windows settings"),
            CapabilityStatus::Unavailable(_) => tr("Unavailable"),
        };
        let sub = match status {
            CapabilityStatus::Supported => "",
            CapabilityStatus::Limited(reason) | CapabilityStatus::Unavailable(reason) => reason,
            CapabilityStatus::FallbackSettings(uri) => uri,
        };
        let badge_w = (self.ui.p.measure(badge_text, self.ui.tokens.font_sm, 600) + 24.0).max(96.0);
        if let Some(q) = self.row(label, sub, badge_w) {
            let act = status.fallback_uri().map(|uri| Act::OpenSettingsUri(uri.to_string()));
            let r = rect(q.right() - badge_w, q.cy() - 13.0, badge_w, 26.0);
            self.ui.capability_badge(r, status, badge_text, act);
        }
    }
}

macro_rules! picks {
    ($cur:expr, $a:ident . $b:ident; $($label:expr => $val:expr),+ $(,)?) => {
        &[$(($label, $cur == $val, Rc::new(|c: &mut Config| c.$a.$b = $val) as Change)),+]
    };
}

pub fn island_name(i: Island) -> &'static str {
    match i {
        Island::Status => tr("Clock and status"),
        Island::Tray => tr("Tray icons"),
        Island::Pill => tr("Pill"),
        Island::Apps => tr("Apps"),
        Island::Memory => tr("Memory"),
        Island::Cpu => tr("Processor"),
        Island::Disk => tr("Disks"),
        Island::Network => tr("Network"),
        Island::Ai => tr("AI limits"),
        Island::Github => "GitHub",
        Island::ScreenTime => tr("Screen time"),
        Island::Wallpaper => tr("Wallpaper"),
        Island::ShowDesktop => tr("Show desktop"),
    }
}

fn rows(l: &mut List, p: Page) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    match p {
        Page::General => {
            l.section(tr("Basics"));
            let all = goat_core::i18n::locales();
            let label = goat_core::i18n::find(&cfg.general.language).map_or(tr("Auto"), |l| l.name());
            let widest = all.iter().map(|l| l.name()).chain([tr("Auto")]).map(|n| l.ui.p.measure(n, 13.0, 600)).fold(0.0, f32::max);
            l.select(tr("Language"), "", label, widest, Menu::Language);
            l.field(tr("What to call you"), "", Field::Name, st.user.split(' ').next().unwrap_or(""));
            l.pick(tr("Size"), "", picks!(cfg.general.size, general.size; tr("Small") => Size::Small, tr("Normal") => Size::Normal, tr("Large") => Size::Large, tr("Larger") => Size::Larger));
            l.pick(tr("Clock"), "", picks!(cfg.general.clock, general.clock; tr("Automatic") => Clock::Auto, tr("24 h") => Clock::H24, tr("12 h") => Clock::H12));
            l.toggle(tr("Week starts on Monday"), "", cfg.general.week_starts_monday, |c| c.general.week_starts_monday ^= true);
            l.section("Windows");
            l.switch(tr("Start with Windows"), "", st.autostart, Act::Autostart(!st.autostart));
            l.toggle(tr("Replace the taskbar"), tr("The Windows taskbar hides while this runs"), cfg.general.replace_taskbar, |c| c.general.replace_taskbar ^= true);
            l.toggle(tr("Step aside for games"), tr("Hides the bar in full-screen games. Win and Alt+Tab follow your shortcut settings"), cfg.games.step_aside, |c| c.games.step_aside ^= true);
            l.section(tr("Performance"));
            let effective = st.effective_performance_profile();
            let perf_sub = if cfg.performance.auto_adapt && effective != cfg.performance.profile {
                format!("{}: {}", tr("Active now"), profile_name(effective))
            } else {
                tr("Balances responsiveness, animation budget, and GPU memory trimming").to_string()
            };
            l.pick_wide(
                tr("Performance profile"),
                &perf_sub,
                picks!(
                    cfg.performance.profile,
                    performance.profile;
                    tr("Eco") => PerformanceProfile::Eco,
                    tr("Balanced") => PerformanceProfile::Balanced,
                    tr("Performance") => PerformanceProfile::Performance,
                    tr("Gaming") => PerformanceProfile::Gaming,
                    tr("Presentation") => PerformanceProfile::Presentation
                ),
            );
            l.toggle(
                tr("Adapt automatically"),
                tr("Switches to Eco on battery saver, Gaming in games, and Presentation in Focus or Do Not Disturb"),
                cfg.performance.auto_adapt,
                |c| c.performance.auto_adapt ^= true,
            );
        }
        Page::Look => {
            l.section(tr("Glass"));
            l.pick(tr("Theme"), "", picks!(cfg.look.theme, look.theme; tr("Dark") => Theme::Dark, tr("Light") => Theme::Light, tr("Like Windows") => Theme::Auto));
            l.pick(
                tr("Background"),
                tr("Live blurs what is behind; wallpaper costs less"),
                picks!(cfg.look.glass, look.glass; tr("Live") => Glass::Live, tr("Wallpaper") => Glass::Wallpaper, tr("Solid") => Glass::Solid),
            );
            if let Some(q) = l.row(tr("Tint"), tr("How strongly the glass is coloured"), 230.0) {
                let r = rect(q.right() - 220.0, q.cy() - 15.0, 220.0, 30.0);
                l.ui.slider(r, (cfg.look.tint - 0.3) / 0.65, None, tr("Tint"), Slide::Tint);
            }
            accent(l);
            l.field(tr("Typeface"), tr("Name of an installed font; empty for the system one"), Field::Font, "Segoe UI");
            l.section(tr("Motion"));
            l.pick(tr("Character"), "", picks!(cfg.look.style, look.style; tr("Springy") => MotionStyle::Springy, tr("Calm") => MotionStyle::Calm));
            l.pick(tr("Speed"), "", picks!(cfg.look.speed, look.speed; tr("Relaxed") => MotionSpeed::Relaxed, tr("Normal") => MotionSpeed::Normal, tr("Snappy") => MotionSpeed::Snappy));
            l.toggle(tr("Scroll long titles"), "", cfg.look.marquee, |c| c.look.marquee ^= true);
            l.toggle(tr("Colour from the album cover"), "", cfg.look.album_colour, |c| c.look.album_colour ^= true);
            if !st.look.animations {
                l.note(tr("Animation effects are switched off in Windows, so everything appears at once here too."));
            }
        }
        Page::Bar => {
            l.section(tr("Position"));
            l.pick(tr("Place on the screen"), "", picks!(cfg.bar.edge, bar.edge; tr("Bottom") => Edge::Bottom, tr("Top") => Edge::Top));
            l.toggle(tr("On every screen"), "", cfg.bar.all_screens, |c| c.bar.all_screens ^= true);
            if cfg.bar.all_screens {
                l.pick(
                    tr("Open apps"),
                    tr("On the bar of each screen"),
                    picks!(cfg.bar.apps_on, bar.apps_on; tr("All") => AppsOn::Everywhere, tr("All on main") => AppsOn::MainAndOwn, tr("Only its own") => AppsOn::Own),
                );
            }
            l.toggle(tr("Floating panels"), tr("Open panels without moving the icons on the bar"), cfg.bar.floating_panels, |c| c.bar.floating_panels ^= true);
            l.pick(
                tr("Hide by itself"),
                tr("Touch the screen edge to bring it back"),
                picks!(cfg.bar.hide, bar.hide; tr("Never") => Hide::Never, tr("When in the way") => Hide::Covered, tr("Always") => Hide::Always),
            );
            match cfg.bar.hide {
                Hide::Never => l.toggle(tr("Keep space for the bar"), tr("Maximised windows end above it"), cfg.bar.reserve_space, |c| c.bar.reserve_space ^= true),
                Hide::Covered => l.note(tr("The bar leaves while a window reaches it. The pill still comes out for notifications, codes and the volume.")),
                Hide::Always => l.note(tr("The pill still comes out for notifications, codes and the volume.")),
            }
            l.section(tr("Islands"));
            l.note(tr("Drag islands along the bar to arrange them."));
            l.button(tr("Tray icons"), "", tr("Choose"), Act::Open(What::Quick(Quick::Tray)));
            for i in Island::ALL.iter().copied().filter(|i| !i.fixed() && *i != Island::Tray) {
                let on = cfg.bar.order.contains(&i);
                l.switch(island_name(i), "", on, Act::Set(Rc::new(move |c| if on { c.bar.order.retain(|x| *x != i) } else { c.bar.order.push(i) })));
            }
            if cfg.bar.order.contains(&Island::Disk) {
                l.pick(tr("On the disk island"), "", picks!(cfg.bar.disk, bar.disk; tr("Free space") => DiskShows::Free, tr("Activity") => DiskShows::Activity));
            }
            l.section(tr("Apps"));
            l.toggle(tr("Middle-click to close an app"), tr("Closes all its windows instead of opening a new one"), cfg.bar.middle_click_closes, |c| c.bar.middle_click_closes ^= true);
            if let Some(q) = l.row(tr("App icon size"), "", 250.0) {
                let size = cfg.bar.icon_size;
                let slider = rect(q.right() - 198.0, q.cy() - 14.0, 132.0, 28.0);
                let range = Bar::ICON_SIZE_MAX - Bar::ICON_SIZE_MIN;
                l.ui.slider(slider, (size - Bar::ICON_SIZE_MIN) / range, None, tr("App icon size"), Slide::IconSize);
                let color = l.ui.c.text;
                l.ui.right(&format!("{} px", size as u32), rect(q.right() - 58.0, q.y, 58.0, q.h), 12.5, 400, color);
            }
            l.toggle(tr("Magnify icons"), "", cfg.bar.magnify, |c| c.bar.magnify ^= true);
            l.toggle(tr("Show names while pointing"), "", cfg.bar.labels, |c| c.bar.labels ^= true);
            for id in &cfg.bar.hidden_apps {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Hidden from the bar"), tr("Show again"), Act::Set(Rc::new(move |c| c.bar.hidden_apps.retain(|x| *x != k))));
            }
        }
        Page::Island => {
            let ic = &st.island_cfg;
            let bool_act = |t: &'static str, k: &'static str, cur: bool| Act::IslandSet(t, k, if cur { "false" } else { "true" }.into());
            let str_opt = |t: &'static str, k: &'static str, val: &str, label: &str, cur: &str| {
                (label.to_string(), cur == val, Act::IslandSet(t, k, format!("\"{val}\"")))
            };

            match st.island_section {
                IslandSection::Overview => {
                    l.section("Choose a category");
                    let popups_on = [
                        ic.popup_volume,
                        ic.popup_mic,
                        ic.popup_caps_lock,
                        ic.popup_brightness,
                        ic.popup_bluetooth,
                        ic.popup_bluetooth_gone,
                        ic.popup_wifi,
                        ic.popup_notifications,
                    ]
                    .into_iter()
                    .filter(|&v| v)
                    .count();
                    let tabs_sub = format!("{} / {} active", ic.panels.len(), goat_island::ISLAND_PANELS.len());
                    let popups_sub = format!("{popups_on} / 8 enabled");
                    l.button("Display & position", "Screen, shape, fullscreen & maximised windows", tr("Open"), Act::IslandSection(IslandSection::Display));
                    l.button("Behaviour & appearance", "Open trigger, shortcut, idle clock & glass style", tr("Open"), Act::IslandSection(IslandSection::Behaviour));
                    l.button("Popups", &popups_sub, tr("Open"), Act::IslandSection(IslandSection::Popups));
                    l.button("Tabs", &tabs_sub, tr("Open"), Act::IslandSection(IslandSection::Tabs));
                    l.button("Music, Calendar & Data", "Lyrics, event notes, notifications & data folder", tr("Open"), Act::IslandSection(IslandSection::Features));
                }
                IslandSection::Display => {
                    l.choose(
                        "Screen",
                        "Which monitor shows the island",
                        &[
                            str_opt("general", "follow", "follow", "Follow mouse", &ic.follow),
                            str_opt("general", "follow", "primary", "Main screen", &ic.follow),
                            str_opt("general", "follow", "other", "Other screen", &ic.follow),
                        ],
                    );
                    l.choose(
                        "Shape",
                        "Hanging joins the top edge like a laptop notch",
                        &[
                            ("Hanging".into(), ic.shape_hanging, Act::IslandSet("island", "shape", "\"hanging\"".into())),
                            ("Floating".into(), !ic.shape_hanging, Act::IslandSet("island", "shape", "\"floating\"".into())),
                        ],
                    );
                    l.switch("Hide in fullscreen", "Games and videos get the whole screen", ic.hide_in_fullscreen, bool_act("island", "hide_in_fullscreen", ic.hide_in_fullscreen));
                    l.switch(
                        "Always show clock in fullscreen",
                        "Keeps the clock pill visible even when a fullscreen app is open",
                        ic.fullscreen_clock,
                        bool_act("island", "fullscreen_clock", ic.fullscreen_clock),
                    );
                    l.choose(
                        "Over maximised windows",
                        "Shrink to a thin line so it never covers tabs",
                        &[
                            ("Thin line".into(), ic.dodge_slim, Act::IslandSet("island", "dodge", "\"slim\"".into())),
                            ("Keep pill".into(), !ic.dodge_slim, Act::IslandSet("island", "dodge", "\"off\"".into())),
                        ],
                    );
                    l.switch("Keep room for the island", "Maximised and snapped windows stop below it", ic.reserve, bool_act("island", "reserve", ic.reserve));
                }
                IslandSection::Behaviour => {
                    l.choose(
                        "Open island",
                        "Point at the closed island, or click it",
                        &[
                            ("Hover".into(), !ic.open_on_click, Act::IslandSet("island", "open_on", "\"hover\"".into())),
                            ("Click".into(), ic.open_on_click, Act::IslandSet("island", "open_on", "\"click\"".into())),
                        ],
                    );
                    l.choose(
                        "Open island key",
                        "Opens or closes the island from any app",
                        &[
                            str_opt("island", "key", "alt+`", "Alt+`", &ic.island_key),
                            str_opt("island", "key", "ctrl+shift+space", "Ctrl+Shift+Space", &ic.island_key),
                            str_opt("island", "key", "off", "Off", &ic.island_key),
                        ],
                    );
                    l.choose(
                        "When nothing is playing",
                        "What the closed island shows",
                        &[
                            str_opt("island", "idle", "clock", "Clock", &ic.idle),
                            str_opt("island", "idle", "line", "Thin line", &ic.idle),
                            str_opt("island", "idle", "pill", "Empty pill", &ic.idle),
                            str_opt("island", "idle", "hidden", "Hidden", &ic.idle),
                        ],
                    );
                    l.choose(
                        "Date on the island's clock",
                        "Shown beside the time",
                        &[
                            str_opt("island", "clock_date", "none", "Off", &ic.clock_date),
                            str_opt("island", "clock_date", "weekday", "Weekday", &ic.clock_date),
                            str_opt("island", "clock_date", "day", "Day", &ic.clock_date),
                            str_opt("island", "clock_date", "short", "Windows", &ic.clock_date),
                        ],
                    );
                    l.switch("Solid when closed", "Windows behind don't show through", ic.solid, bool_act("island", "solid", ic.solid));
                    l.switch("Windows accent colour", "Follows Windows accent when it changes", ic.windows_accent, bool_act("general", "windows_accent", ic.windows_accent));
                }
                IslandSection::Popups => {
                    l.switch("Volume", "", ic.popup_volume, bool_act("popups", "volume", ic.popup_volume));
                    l.switch("Microphone mute", "", ic.popup_mic, bool_act("popups", "mic", ic.popup_mic));
                    l.switch("Caps Lock", "", ic.popup_caps_lock, bool_act("popups", "caps_lock", ic.popup_caps_lock));
                    l.switch("Brightness", "", ic.popup_brightness, bool_act("popups", "brightness", ic.popup_brightness));
                    l.switch("Bluetooth devices", "", ic.popup_bluetooth, bool_act("popups", "bluetooth", ic.popup_bluetooth));
                    l.switch("Bluetooth disconnecting", "", ic.popup_bluetooth_gone, bool_act("popups", "bluetooth_gone", ic.popup_bluetooth_gone));
                    l.switch("Wi-Fi", "When a network connects or disconnects", ic.popup_wifi, bool_act("popups", "wifi", ic.popup_wifi));
                    l.switch("Notifications", "New notifications drop down from the island", ic.popup_notifications, bool_act("popups", "notifications", ic.popup_notifications));
                }
                IslandSection::Tabs => {
                    for &(id, label) in goat_island::ISLAND_PANELS {
                        let on = ic.panels.iter().any(|p| p == id);
                        l.switch(label, "", on, Act::IslandTogglePanel(id));
                    }
                }
                IslandSection::Features => {
                    l.section("Music");
                    l.switch("Thin line while music plays", "Hover to see the music", ic.music_line, bool_act("island", "music_line", ic.music_line));
                    l.switch("Song title on the closed island", "Title and artist beside the cover", ic.music_title, bool_act("island", "music_title", ic.music_title));
                    l.switch("Synced lyrics", "Fetched from LRCLIB using song title and artist", ic.music_lyrics, bool_act("music", "lyrics", ic.music_lyrics));
                    l.switch("Lyrics on closed island", "Show the current line while playing", ic.music_closed_lyrics, bool_act("music", "closed_lyrics", ic.music_closed_lyrics));
                    l.switch("Pin lyrics over maximised windows", "Keep lyrics visible instead of shrinking", ic.music_pin_closed_lyrics, bool_act("music", "pin_closed_lyrics", ic.music_pin_closed_lyrics));
                    l.switch("Island in the music's colour", "While something plays", ic.music_tint, bool_act("music", "tint", ic.music_tint));
                    l.switch("Clock while music plays", "On the closed island", ic.music_clock, bool_act("music", "clock", ic.music_clock));
                    l.switch("Only icons on music buttons", "App icons without names", ic.music_icons_only, bool_act("music", "icons_only", ic.music_icons_only));
                    l.section("Calendar, Clipboard & Notifications");
                    l.switch("A note before calendar events", "10 minutes before each event starts", ic.calendar_notes, bool_act("calendar", "notes", ic.calendar_notes));
                    l.switch("Paste on click (Island clipboard)", "Clicking an item pastes it into the active app", ic.clipboard_paste_on_click, bool_act("clipboard", "paste_on_click", ic.clipboard_paste_on_click));
                    l.switch("Show notifications in island", "Mirror Windows notifications in the island", ic.notif_enabled, bool_act("notifications", "enabled", ic.notif_enabled));
                    l.switch("Pop up when Windows banners are off", "Show only on the island", ic.notif_without_banners, bool_act("notifications", "without_banners", ic.notif_without_banners));
                    l.section("Data");
                    l.button("Island data folder", "Island config, notes, tasks and backups", tr("Open folder"), Act::Url(goat_island::island_data_dir().to_string_lossy().into_owned()));
                }
            }
        }
        Page::Home => {
            l.section(tr("What the pill opens"));
            l.toggle(tr("Music"), "", cfg.home.media, |c| c.home.media ^= true);
            l.toggle(tr("Timer and focus"), "", cfg.home.timer, |c| c.home.timer ^= true);
            l.toggle(tr("Stash"), tr("Remembers what you copied"), cfg.home.stash, |c| c.home.stash ^= true);
            l.toggle(tr("To do"), "", cfg.home.todo, |c| c.home.todo ^= true);
            l.toggle(tr("Notifications"), "", cfg.home.notifications, |c| c.home.notifications ^= true);
            l.toggle(tr("Calendar"), "", cfg.home.calendar, |c| c.home.calendar ^= true);
            l.section(tr("Focus"));
            l.pick(tr("Length"), "", picks!(cfg.home.focus_minutes, home.focus_minutes; "15" => 15, "25" => 25, "45" => 45, "60" => 60, "90" => 90));
        }
        Page::Search => {
            l.section(tr("Search"));
            l.pick(
                tr("Search the web with"),
                "",
                picks!(cfg.search.engine, search.engine; "Google" => Engine::Google, "DuckDuckGo" => Engine::DuckDuckGo, "Bing" => Engine::Bing, "Brave" => Engine::Brave),
            );
            l.toggle(tr("Find files"), tr("Uses the index Windows already keeps"), cfg.search.files, |c| c.search.files ^= true);
            l.section(tr("Start"));
            l.toggle(tr("Show recent files"), "", cfg.search.recent, |c| c.search.recent ^= true);
            l.toggle(tr("Show all apps"), tr("Without them only the pinned ones; search still finds everything"), cfg.search.all_apps, |c| c.search.all_apps ^= true);
            l.section(tr("Good to know"));
            l.note(tr("Type a sum to calculate it, “timer 10” to start a timer, “yt”, “gh”, “wiki” or “maps” and a few words to search there."));
        }
        Page::Alerts => {
            l.section(tr("Notifications"));
            l.toggle(tr("Do not disturb"), tr("New ones wait quietly in the home panel"), cfg.alerts.do_not_disturb, |c| c.alerts.do_not_disturb ^= true);
            l.toggle(tr("Show in the pill"), "", cfg.alerts.in_pill, |c| c.alerts.in_pill ^= true);
            l.pick(tr("For how long"), "", picks!(cfg.alerts.seconds, alerts.seconds; tr("4 s") => 4, tr("6 s") => 6, tr("10 s") => 10, tr("20 s") => 20));
            l.toggle(tr("Offer login codes"), tr("A code from a message is one click from the clipboard"), cfg.alerts.codes, |c| c.alerts.codes ^= true);
            l.toggle(tr("Screenshots"), tr("They wait in the pill for a moment, to be dragged where you need them"), cfg.alerts.shots, |c| c.alerts.shots ^= true);
            l.section("T3 Code");
            l.pick(
                tr("Agents"),
                if !cfg.ai.t3 {
                    tr("Nothing is read")
                } else if st.found.t3.is_some() {
                    tr("The pill tells, a click opens the thread")
                } else {
                    tr("T3 Code is not on this computer")
                },
                picks!(cfg.alerts.agents, alerts.agents; tr("Off") => Agents::Off, tr("When needed") => Agents::Needed, tr("Also when done") => Agents::All),
            );
            l.section(tr("From other programs"));
            for id in &cfg.alerts.muted {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Muted"), tr("Unmute"), Act::Set(Rc::new(move |c| c.alerts.muted.retain(|x| *x != k))));
            }
            if st.notes_denied {
                l.button(tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"), tr("Open settings"), Act::OpenSettingsUri("ms-settings:privacy-notifications".into()));
            }
            l.button(tr("Windows shows its own banners too"), tr("You can switch them off there"), tr("Open settings"), Act::OpenSettingsUri("ms-settings:notifications".into()));
        }
        Page::Keys => {
            l.section(tr("Taken over from Windows"));
            l.toggle(tr("Windows key"), tr("Start, Win+1–9, Win+A, Win+N, Win+B, Win+S"), cfg.general.win_key, |c| c.general.win_key ^= true);
            l.toggle("Alt+Tab", tr("Live window switcher; type to filter, Del closes"), cfg.general.alt_tab, |c| c.general.alt_tab ^= true);
            l.toggle(tr("Volume keys"), tr("The pill shows the volume instead of the Windows bubble"), cfg.general.media_keys, |c| c.general.media_keys ^= true);
            l.toggle(
                "Win+V",
                if cfg.feeds.clipboard { tr("What you copied, with pictures and a search") } else { tr("Needs “Remember what I copy”, under Privacy") },
                cfg.general.clips_key,
                |c| c.general.clips_key ^= true,
            );
            l.section(tr("All shortcuts"));
            for (k, t) in [
                ("Win", tr("Start and search")),
                ("Win + 1…9", tr("Open or switch to an app on the bar")),
                ("Win + Shift + 1…9", tr("New window of that app")),
                ("Win + A", tr("Quick settings")),
                ("Win + N", tr("Notifications")),
                ("Win + B", tr("Apps in the background")),
                ("Win + V", tr("What you copied")),
                ("Win + Ctrl + V", tr("Sound")),
                ("Alt + Tab", tr("Switch windows")),
                ("Ctrl + Alt + Tab", tr("Mission control")),
                ("Ctrl + ↵", tr("Open a result as administrator")),
                ("Esc", tr("Close")),
            ] {
                if let Some(q) = l.row(t, "", 190.0) {
                    let w = l.ui.p.measure(k, 12.5, 600) + 20.0;
                    let r = rect(q.right() - w, q.cy() - 13.0, w, 26.0);
                    l.ui.p.fill(r, 8.0, l.ui.c.track);
                    l.ui.center(k, r, 12.5, 600, l.ui.c.dim);
                }
            }
            l.note(tr("While a window that runs as administrator is in front, Windows keeps these keys to itself."));
        }
        Page::Ai => {
            l.section(tr("Where the numbers come from"));
            let t3_sub = if !cfg.ai.t3 {
                tr("Nothing is read").to_string()
            } else if let Some(n) = st.found.t3 {
                format!("{} {}", tr("Found:"), plural(n as u64, "account with limits", "accounts with limits"))
            } else {
                tr("Not on this PC. It knows the limits of all accounts you use in it").to_string()
            };
            l.toggle("T3 Code", &t3_sub, cfg.ai.t3, |c| c.ai.t3 ^= true);
            let (now, sub) = match (cfg.ai.claude, st.claude_ready, st.found.claude) {
                (true, true, _) => (Claude::Code, tr("Connected: limits update while you use it")),
                (true, _, true) => (Claude::App, tr("Claude Code also tells when limits start over")),
                (true, false, false) => (Claude::App, tr("Claude Code was not found on this computer")),
                (false, _, _) => (Claude::Off, tr("Nothing is read")),
            };
            let mut ways = vec![(tr("Off"), Claude::Off), (tr("App"), Claude::App), ("Claude Code", Claude::Code)];
            ways.retain(|w| w.1 != Claude::App || !cfg.ai.claude || st.found.claude);
            l.choose("Claude", sub, &ways.into_iter().map(|(n, c)| (n.to_string(), now == c, Act::Claude(c))).collect::<Vec<_>>());
            l.toggle(
                "Codex",
                if cfg.ai.codex { tr("Reads what it writes down on this PC") } else { tr("Nothing is read") },
                cfg.ai.codex,
                |c| c.ai.codex ^= true,
            );
            for (i, s) in cfg.ai.sources.iter().enumerate() {
                let name = if s.starts_with("https://") { short_url(s) } else { goat_platform::util::file_stem(s) };
                let sub = match st.found.own.get(i) {
                    Some(0) => tr("No limits in there").to_string(),
                    Some(n) => plural(*n as u64, "account with limits", "accounts with limits"),
                    None => String::new(),
                };
                let gone = s.clone();
                l.button(&name, &sub, tr("Remove"), Act::Set(Rc::new(move |c| c.ai.sources.retain(|x| *x != gone))));
            }
            l.field(tr("Something else"), tr("A JSON file or an https:// address"), Field::Limits, "C:\\…\\limits.json");
            l.button(tr("Example of such a file"), tr("Any program or script can write one"), tr("Copy"), Act::Copy(EXAMPLE.into()));
            if !st.accounts.is_empty() {
                l.section(tr("Accounts"));
                for (p, seat) in st.accounts.iter().zip(seats(&cfg.ai, &st.accounts)) {
                    let used = p.main(cfg.ai.number, utc(st)).map_or(String::new(), |w| limit(&cfg.ai, w.used));
                    let sub = if p.maker == p.name { used } else { format!("{}, {used}", p.maker) };
                    let to = |s: Seat| -> Change {
                        let id = p.id.clone();
                        Rc::new(move |c: &mut Config| {
                            c.ai.accounts.insert(id.clone(), s);
                        })
                    };
                    l.pick(&p.name, &sub, &[(tr("On the bar"), Seat::Bar), (tr("In the panel"), Seat::Panel), (tr("Hidden"), Seat::Hidden)].map(|(n, s)| (n, seat == s, to(s))));
                }
            }
            l.section(tr("On the bar"));
            l.pick(
                tr("How much to show"),
                tr("A click always shows everything"),
                picks!(cfg.ai.detail, ai.detail; tr("Only rings") => Detail::Rings, tr("Numbers") => Detail::Numbers, tr("Names too") => Detail::Names),
            );
            l.pick(tr("Numbers and rings show"), "", picks!(cfg.ai.count, ai.count; tr("What is left") => Count::Left, tr("What is used") => Count::Used));
            l.pick(tr("Which limit"), "", picks!(cfg.ai.number, ai.number; tr("The most used") => Number::Fullest, tr("Session") => Number::Session, tr("Week") => Number::Week));
            let on = cfg.bar.order.contains(&Island::Ai);
            l.switch(tr("Show this island"), "", on, Act::Set(Rc::new(move |c| if on { c.bar.order.retain(|x| *x != Island::Ai) } else { c.bar.order.push(Island::Ai) })));
            l.section(tr("Notifications"));
            l.toggle(tr("Tell me about my limits"), tr("When one is nearly used up, and when it is back"), cfg.ai.warn, |c| c.ai.warn ^= true);
        }
        Page::Feeds => {
            l.section(tr("Weather"));
            match &cfg.weather.town {
                Some(t) => l.button(&t.name, &t.region, tr("Remove"), Act::Set(Rc::new(|c| c.weather.town = None))),
                None => {
                    l.field(tr("Town"), tr("Weather comes from Open-Meteo once you choose one"), Field::Town, tr("Search for a town"));
                    for t in st.towns.iter().take(6) {
                        l.button(&t.name, &t.region, tr("Choose"), Act::Town(t.clone()));
                    }
                }
            }
            l.pick(tr("Units"), "", picks!(cfg.weather.units, weather.units; "°C" => Units::Celsius, "°F" => Units::Fahrenheit));
            l.section(tr("Calendars"));
            for (i, u) in cfg.feeds.calendars.iter().enumerate() {
                l.button(
                    &short_url(u),
                    tr("Refreshes every half hour"),
                    tr("Remove"),
                    Act::Set(Rc::new(move |c| {
                        if i < c.feeds.calendars.len() {
                            c.feeds.calendars.remove(i);
                        }
                    })),
                );
            }
            l.field(tr("Add a calendar"), tr("Private .ics address from Google, Outlook or Apple"), Field::Calendar, "https://…");
            l.section(tr("Accounts"));
            l.field("GitHub", tr("Shows public contributions of this user"), Field::Github, tr("User name"));
        }
        Page::Privacy => {
            l.section(tr("What stays here"));
            l.note(tr("There is no account and no tracking. Notes, clipboard and screen time live in one folder on this PC and are never sent anywhere."));
            l.note(tr("Password-manager copies and cloud-restricted clipboard items are skipped by policy. Login codes are forgotten when goat closes, unless you pin one."));
            l.section(tr("Clipboard"));
            l.toggle(tr("Remember what I copy"), tr("Passwords from password managers are always skipped"), cfg.feeds.clipboard, |c| c.feeds.clipboard ^= true);
            if cfg.feeds.clipboard {
                if st.clip_paused {
                    l.button(tr("Clipboard capture"), tr("Paused"), tr("Resume"), Act::ResumeClipboard);
                } else {
                    l.button(tr("Clipboard capture"), tr("Active"), tr("Pause"), Act::PauseClipboard);
                }
            }
            let legacy_sub = match &st.legacy_private {
                Some(status) if status.any() => tr("Unsealed legacy items or unpinned login codes were found"),
                Some(_) => tr("No unsealed legacy private items found"),
                None => "",
            };
            let armed_legacy = st.confirm_purge_legacy.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(5));
            if armed_legacy {
                l.choose(
                    tr("Purge legacy private items?"),
                    legacy_sub,
                    &[(tr("Purge").into(), false, Act::PurgeLegacyClipboard), (tr("Cancel").into(), false, Act::ArmPurgeLegacyClipboard(false))],
                );
            } else {
                l.button(tr("Legacy private clipboard"), legacy_sub, tr("Purge legacy private items"), Act::ArmPurgeLegacyClipboard(true));
            }
            l.section(tr("AI usage"));
            l.note(tr("Disabled AI providers never read local caches, files, or conversations."));
            l.toggle("T3 Code", if cfg.ai.t3 { tr("Opted in") } else { tr("Nothing is read") }, cfg.ai.t3, |c| c.ai.t3 ^= true);
            l.switch("Claude", if cfg.ai.claude { tr("Opted in") } else { tr("Nothing is read") }, cfg.ai.claude, Act::Claude(if cfg.ai.claude { Claude::Off } else { Claude::App }));
            l.toggle("Codex", if cfg.ai.codex { tr("Opted in") } else { tr("Nothing is read") }, cfg.ai.codex, |c| c.ai.codex ^= true);
            l.button(tr("AI limits"), "", tr("Settings"), Act::Open(What::Settings(Page::Ai)));
            l.section(tr("Screen time"));
            l.toggle(tr("Record screen time"), tr("Counts active foreground app time locally on this PC"), cfg.feeds.screen_time, |c| c.feeds.screen_time ^= true);
            let armed_screen = st.confirm_clear_screen_time.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(5));
            if armed_screen {
                l.choose(
                    tr("Clear screen time history?"),
                    "",
                    &[(tr("Clear").into(), false, Act::ClearScreenTime), (tr("Cancel").into(), false, Act::ArmClearScreenTime(false))],
                );
            } else {
                l.button(tr("Screen time history"), "", tr("Clear history"), Act::ArmClearScreenTime(true));
            }
            l.section(tr("Notifications"));
            let notif_scope = if !cfg.reads_notifications() {
                tr("Disabled: notifications are not read")
            } else if st.notes_denied {
                tr("Blocked by Windows privacy settings")
            } else {
                tr("Read only while the home panel, pill, or login codes use them")
            };
            if st.notes_denied {
                l.button(tr("Notification access"), notif_scope, tr("Open settings"), Act::OpenSettingsUri("ms-settings:privacy-notifications".into()));
            } else {
                l.button(tr("Notification access"), notif_scope, tr("Settings"), Act::Open(What::Settings(Page::Alerts)));
            }
            l.section(tr("What goes online"));
            let https_ai = cfg.ai.sources.iter().filter(|s| s.starts_with("https://")).count();
            let feeds_summary = format!(
                "{}: {} · {}: {} · GitHub: {} · {}: {} · AI URLs: {}",
                tr("Weather"),
                if cfg.weather.town.is_some() { tr("On") } else { tr("Off") },
                tr("Calendars"),
                cfg.feeds.calendars.len(),
                if cfg.feeds.github.is_empty() { tr("Off") } else { tr("On") },
                tr("Updates"),
                if cfg.general.updates { tr("On") } else { tr("Off") },
                https_ai,
            );
            l.note(&feeds_summary);
            l.note(tr("Optional online features: weather (Open-Meteo), calendars at the addresses you add, public contributions from GitHub, and update checks. Web searches open in your browser."));
            l.section(tr("Your data"));
            l.button(tr("Your data"), "", tr("Open folder"), Act::Url(goat_platform::util::data_dir().to_string_lossy().into_owned()));
            let armed_cache = st.confirm_clear_cache.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(5));
            if armed_cache {
                l.choose(
                    tr("Clear cached data?"),
                    tr("Removes cached weather, calendars, and icons; keeps notes, tasks, clipboard, and settings"),
                    &[(tr("Clear").into(), false, Act::ClearCache), (tr("Cancel").into(), false, Act::ArmClearCache(false))],
                );
            } else {
                l.button(tr("Cached data"), tr("Icons, weather, and downloaded calendar copies"), tr("Clear cached data"), Act::ArmClearCache(true));
            }
        }
        Page::Diagnostics => {
            let snap = st.diagnostics_snapshot(
                &goat_platform::util::data_dir(),
                crate::update::CHECK_UPDATES_ENABLED,
                crate::update::AUTO_INSTALL_ENABLED,
            );
            l.section(tr("Diagnostics"));
            l.note(tr("Redacted system report: excludes usernames, folder paths, clipboard items, window titles, notes, URLs, and secrets."));
            l.button(tr("Redacted diagnostics"), "", tr("Copy redacted diagnostics"), Act::CopyDiagnostics);
            l.diagnostic(tr("Version"), &format!("{} ({})", snap.version, snap.arch), Some(true));
            l.diagnostic(tr("Windows build"), &snap.windows_build, Some(true));
            l.diagnostic(tr("Runtime mode"), snap.mode, Some(!st.safe_mode));
            l.diagnostic(
                tr("Performance profile"),
                &format!("{} ({})", snap.performance_profile, if snap.auto_adapt { tr("Auto") } else { tr("Manual") }),
                Some(true),
            );
            l.diagnostic(
                tr("D3D11 device"),
                &format!("gen {}, {} recoveries", snap.d3d11_generation, snap.d3d11_recoveries),
                Some(snap.d3d11_recoveries == 0),
            );
            l.diagnostic(tr("Hook health"), if snap.hook_healthy { tr("Healthy") } else { tr("Paused") }, Some(snap.hook_healthy));
            l.diagnostic(
                tr("Conflicts and refusals"),
                &format!("{} / {}", snap.conflict_count, snap.refusal_count),
                Some(snap.conflict_count == 0 && snap.refusal_count == 0),
            );
            l.diagnostic(
                tr("Memory and handles"),
                &format!("{:.1} MB · {} handles", snap.working_set_bytes as f64 / (1024.0 * 1024.0), snap.handle_count),
                Some(true),
            );
            l.section(tr("Quick Controls capabilities"));
            for (kind, status) in snap.capabilities.iter() {
                l.capability(kind, status);
            }
        }
        Page::About => {
            if st.safe_mode {
                l.section(tr("Safe mode"));
                let notice = if st.persistent_safe_mode {
                    tr("Repeated crashes were detected. Taskbar takeover, global hotkeys, and clipboard capture are paused.")
                } else {
                    tr("Running in safe mode without taskbar takeover, hotkeys, or clipboard capture.")
                };
                l.note(notice);
                l.button(tr("Safe mode"), "", tr("Exit safe mode"), Act::ExitSafeMode);
            }
            l.section(goat_core::APP);
            let title = format!("{} {}", tr("Version"), Version::own());
            let (sub, label) = if let Some(r) = st.update.newer() {
                (tr("New version"), tr("Update to {}").replace("{}", &r.version.to_string()))
            } else {
                ("goat", tr("Look for new versions").into())
            };
            l.button(&title, sub, &label, Act::Open(What::Update));
            l.toggle(tr("Look for new versions"), "", cfg.general.updates, |c| c.general.updates ^= true);
            l.button(tr("Diagnostics"), tr("System health, capabilities, and redacted report"), tr("Open"), Act::Open(What::Settings(Page::Diagnostics)));
            l.note(tr("Free software under the GPL 3.0 licence. An independent project, not connected with Microsoft."));
            l.button(tr("Quit"), tr("The Windows taskbar comes back at once"), tr("Quit"), Act::Quit);
        }
    }
}

/// Limits from anywhere, in the format of `usage::own`.
const EXAMPLE: &str = r#"{"name": "Budget", "windows": [{"label": "Tokens", "used": 40, "of": 200, "resets_at": "2027-02-01", "minutes": 43200}]}"#;

fn accent(l: &mut List) {
    let st = l.ui.st;
    let cur = st.cfg.look.accent.clone();
    let Some(q) = l.row(tr("Accent"), tr("Automatic follows the wallpaper"), 321.0) else { return };
    let c = l.ui.c;
    let choices = ["", "windows", "#7aa2f7", "#a78bfa", "#f472b6", "#fb7185", "#fb923c", "#facc15", "#4ade80", "#2dd4bf"];
    let mut x = q.right();
    for hex in choices.iter().rev() {
        let r = rect(x - 28.0, q.cy() - 13.0, 26.0, 26.0);
        x -= 31.0;
        let letter = match *hex {
            "" => "A",
            "windows" => "W",
            _ => "",
        };
        let own = st.look.accent.filter(|_| *hex == "windows").map(|c| goat_core::color::readable(goat_core::color::rgb(c)));
        let col = own.or(goat_core::color::Color::parse(hex)).unwrap_or(st.accent);
        l.ui.p.circle(r.cx(), r.cy(), 10.0, col);
        if !letter.is_empty() {
            l.ui.center(letter, r, 11.0, 600, goat_core::color::rgb(0x101014));
        }
        if *hex == cur {
            l.ui.p.ring(r.cx(), r.cy(), 12.6, 1.8, 1.0, c.text, c.text);
        }
        let v = hex.to_string();
        let name = match *hex {
            "" => tr("Automatic"),
            "windows" => tr("As in Windows"),
            _ => hex,
        };
        l.ui.spot(r, name, 13.0, Act::Set(Rc::new(move |c| c.look.accent = v.clone()))).role = Role::Radio(*hex == cur);
    }
}

fn island_section_title(s: IslandSection) -> &'static str {
    match s {
        IslandSection::Overview => "Dynamic Island",
        IslandSection::Display => "Display & position",
        IslandSection::Behaviour => "Behaviour & appearance",
        IslandSection::Popups => "Popups",
        IslandSection::Tabs => "Tabs",
        IslandSection::Features => "Music, Calendar & Data",
    }
}

fn short_url(u: &str) -> String {
    let host = u.split("//").nth(1).unwrap_or(u).split('/').next().unwrap_or(u);
    format!("{host}/…")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_pages_include_performance_privacy_and_diagnostics_controls() {
        crate::ui::with_test_gfx(|gfx| {
            let look = goat_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
            let mut st = State::new(Default::default(), look);
            st.refresh_capabilities();
            let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
            let render_page = |st: &State, p: Page| -> Out {
                let mut out = Out::default();
                gfx.offscreen(900, 1200, 1.0, |painter| {
                    let mut ui = Ui::with_tokens(painter, st, ctx, st.design_tokens(1.0));
                    draw(&mut ui, p);
                    body(&mut ui, p);
                    out = ui.out;
                })
                .unwrap();
                out
            };

            let gen = render_page(&st, Page::General);
            assert!(gen.spots.iter().any(|s| s.label == "Eco" && s.detail == "Performance profile"));
            assert!(gen.spots.iter().any(|s| s.label == "Presentation" && s.detail == "Performance profile"));
            assert!(gen.spots.iter().any(|s| s.label == "Adapt automatically"));
            assert!(gen.spots.iter().any(|s| matches!(s.act, Act::Open(What::Settings(Page::Island)))));

            let isl = render_page(&st, Page::Island);
            assert!(isl.spots.iter().any(|s| matches!(s.act, Act::IslandSection(IslandSection::Display))));
            assert!(isl.spots.iter().any(|s| matches!(s.act, Act::IslandSection(IslandSection::Tabs))));

            st.island_section = IslandSection::Display;
            let isl_display = render_page(&st, Page::Island);
            assert!(isl_display.spots.iter().any(|s| matches!(s.act, Act::IslandSection(IslandSection::Overview))));
            assert!(isl_display.spots.iter().any(|s| matches!(s.act, Act::IslandSet("general", "follow", _))));
            assert!(isl_display.spots.iter().any(|s| matches!(s.act, Act::IslandSet("island", "shape", _))));

            st.island_section = IslandSection::Tabs;
            let isl_tabs = render_page(&st, Page::Island);
            assert!(isl_tabs.spots.iter().any(|s| matches!(s.act, Act::IslandTogglePanel("music"))));
            assert!(isl_tabs.spots.iter().any(|s| matches!(s.act, Act::IslandTogglePanel("controls"))));
            st.island_section = IslandSection::Overview;

            let priv_out = render_page(&st, Page::Privacy);
            assert!(priv_out.spots.iter().any(|s| s.label == "Remember what I copy"));
            assert!(priv_out.spots.iter().any(|s| matches!(s.act, Act::PauseClipboard)));
            assert!(priv_out.spots.iter().any(|s| matches!(s.act, Act::ArmPurgeLegacyClipboard(true))));
            assert!(priv_out.spots.iter().any(|s| s.label == "Record screen time"));
            assert!(priv_out.spots.iter().any(|s| matches!(s.act, Act::ArmClearScreenTime(true))));
            assert!(priv_out.spots.iter().any(|s| matches!(s.act, Act::ArmClearCache(true))));

            let diag = render_page(&st, Page::Diagnostics);
            assert!(diag.spots.iter().any(|s| matches!(s.act, Act::CopyDiagnostics)));
            assert!(diag.spots.iter().any(|s| s.role == Role::Diagnostic && s.label == "Runtime mode"));
            assert!(diag.spots.iter().any(|s| s.role == Role::Badge));
        });
    }
}
