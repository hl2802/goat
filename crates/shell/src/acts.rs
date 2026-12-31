//! Doing what was asked for.
use crate::app::{App, Tick};
use crate::jobs;
use crate::overlay::{grows_from, panel_owner, Slot};
use crate::state::*;
use crate::surface::{Poke, STEP};
use crate::views::topic;
use goat_core::edit::TextBox;
use goat_core::i18n::tr;
use goat_core::removal::Remove;
use goat_core::stash::StashKind;
use goat_core::store::{self, OwnEvent, Todo};
use goat_core::{quickadd, rect, Rect};
use goat_platform::{apps, audio, clipboard, media, net, notify, power, taskbar, tray, util, wallpaper, wins};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;

/// Where an action was started.
#[derive(Clone, Copy)]
pub struct At {
    pub monitor: isize,
    pub slot: Slot,
    pub from: Rect,
    pub x: f32,
    pub y: f32,
}

impl App {
    pub fn show_desktop(&mut self) {
        self.close(false);
        if let Some(gen) = self.st.show_desktop_journal.active_generation() {
            let targets = self.st.show_desktop_journal.take_restore_targets(gen, |e| wins::is_window_alive(e.hwnd));
            if !targets.is_empty() && wins::restore_show_desktop_targets(&targets) > 0 {
                self.after(Tick::Windows, 120);
                return;
            }
        }
        let targets = wins::collect_show_desktop_targets();
        if targets.is_empty() {
            return;
        }
        let minimized = wins::minimize_show_desktop_targets(&targets);
        if minimized.is_empty() {
            self.say(tr("Show desktop"), tr("That did not work"));
        } else {
            self.st.show_desktop_journal.record_minimized(minimized);
            self.after(Tick::Windows, 120);
        }
    }
    pub fn act(&mut self, a: Act, at: At) {
        // A menu is gone once something was chosen from it.
        if at.slot == Slot::Menu {
            self.close_menu();
        }
        match a {
            Act::None | Act::Slide(_) => {}
            Act::Open(What::Menu(m)) => {
                // A menu of the bar has nothing to do with the panel that is open next to it.
                if matches!(at.slot, Slot::Bar(i) if self.panel().is_some_and(|p| grows_from(&self.st, p) != Some(i))) {
                    self.close(false);
                }
                self.open_menu(What::Menu(m), at.monitor, at.x, at.y)
            }
            // It must not take the keyboard from whatever the screenshot is for.
            Act::Open(What::Shot) => self.open_soft(What::Shot, at.monitor, at.from),
            Act::Open(w) => {
                let from = matches!(w, What::Windows(_)).then_some(at.from);
                self.open(w, Some(at.monitor), from)
            }
            Act::Toggle(w) => {
                if self.is_open(&w, at.monitor) && !self.soft {
                    self.close(true)
                } else {
                    let from = (self.st.cfg.bar.floating_panels && panel_owner(&w).is_some() || matches!(w, What::Widget(goat_core::config::Island::Apps))).then_some(at.from);
                    self.open(w, Some(at.monitor), from)
                }
            }
            Act::Close => self.close(true),

            Act::App(id) => self.app(&id, at.monitor),
            Act::Windows(id) => self.open(What::Windows(id), Some(at.monitor), Some(at.from)),
            Act::Launch(id) => self.launch(id, false),
            Act::Admin(id) => self.launch(id, true),
            Act::NewWindow(id) => self.launch(id, false),
            Act::Pin(id) => {
                let mut v = self.st.pins().to_vec();
                if !v.contains(&id) {
                    v.push(id);
                }
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::Unpin(id) => {
                let mut v = self.st.pins().to_vec();
                v.retain(|p| *p != id);
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::StartPin(id, on) => {
                let mut v = crate::views::start::pinned(&self.st);
                v.retain(|p| *p != id);
                if on {
                    v.push(id);
                }
                self.set(|c| c.bar.start_pins = Some(v));
            }
            Act::Uninstall(id) => {
                self.expect();
                self.close(false);
                if let Some(a) = self.st.app(&id).cloned() {
                    if matches!(a.remove, Remove::Package(_)) {
                        self.say(&tr("Uninstalling {}").replace("{}", &a.name), "");
                    }
                    jobs::uninstall(&self.link, a);
                }
            }
            Act::HideApp(id) => self.set(|c| c.bar.hidden_apps.push(id)),
            Act::ChooseIcon(id) => {
                self.close(false);
                jobs::choose_icon(&self.link, id);
            }
            Act::ResetIcon(id) => self.set(|c| {
                c.bar.icons.remove(&id);
            }),
            Act::CloseApp(id) => {
                let mut sent = false;
                let mut denied = false;
                for h in self.windows_of(&id, at.monitor) {
                    if wins::close(h) {
                        self.st.pending_close.insert(h, Instant::now());
                        sent = true;
                    } else {
                        denied = true;
                    }
                }
                if sent {
                    self.dirty |= topic::APPS | topic::VIEW;
                    self.after(Tick::Windows, 150);
                } else if denied {
                    self.say(tr("Windows did not allow it"), &self.st.app_name(&id));
                }
            }
            Act::EndTask(id) => {
                let mut pids: Vec<u32> = self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd) == Some(&id)).map(|w| w.pid).collect();
                pids.sort_unstable();
                pids.dedup();
                let failed = pids.into_iter().filter(|p| !end_process_safely(*p)).count();
                if failed > 0 {
                    self.say(tr("Windows did not allow it"), &self.st.app_name(&id));
                }
            }
            Act::EndProcess(pid) => {
                if !end_process_safely(pid) {
                    self.say(tr("Windows did not allow it"), "");
                }
            }
            Act::Window(h) => {
                self.close(false);
                wins::activate(h);
            }
            Act::ShowDesktop => self.show_desktop(),
            Act::CloseWindow(h) => {
                if wins::close(h) {
                    self.st.pending_close.insert(h, Instant::now());
                    self.dirty |= topic::APPS | topic::VIEW;
                    self.after(Tick::Windows, 150);
                } else {
                    self.say(tr("Windows did not allow it"), "");
                }
            }
            Act::MissionControl => self.open_mission_control(at.monitor),
            Act::WindowPalette(h) => {
                let monitor = if at.monitor != 0 { at.monitor } else { self.here() };
                let (x, y) = if at.from.w > 0.0 && at.x == 0.0 && at.y == 0.0 {
                    (at.from.cx(), at.from.y)
                } else {
                    (at.x, at.y)
                };
                self.open_menu(What::Menu(Menu::Window(h)), monitor, x, y);
            }
            Act::SnapWindow(h, preset) => {
                if self.snap_window_to_preset(h, preset, at.monitor) {
                    if self.panel() == Some(&What::Start) {
                        self.close(false);
                    }
                    self.windows();
                    self.dirty |= topic::APPS | topic::VIEW;
                } else {
                    self.st.diag_refusal_count += 1;
                    self.say(tr("Windows did not allow it"), "");
                }
            }
            Act::UndoSnap(h) => {
                let pid = self.window_pid(h);
                let undone = (|| -> Option<()> {
                    if !wins::eligible_to_snap(h) {
                        return None;
                    }
                    let current_seen = wins::window_seen_rect(h)?;
                    let ident = util::process_identity(pid)?;
                    let pre_rect = self.st.snap_undo.pop_undo_if_unmodified_for(h, ident.pid, ident.create_time, current_seen)?;
                    wins::restore_window_rect(h, pre_rect).then_some(())
                })();
                if undone.is_some() {
                    self.windows();
                    self.dirty |= topic::APPS | topic::VIEW;
                } else {
                    self.st.diag_refusal_count += 1;
                    self.say(tr("Windows did not allow it"), "");
                }
            }
            Act::MoveToMonitor(h, mon_id) => {
                let pid = self.window_pid(h);
                let allowed = can_move_window_to_monitor(h, pid);
                let mon = self.screens.iter().map(|s| &s.m).chain(self.st.monitors.iter()).find(|m| m.id == mon_id).cloned();
                let moved = allowed && mon.and_then(|m| wins::landing(h, m.x + m.w / 2, m.y + m.h / 2)).is_some_and(|l| wins::move_to(h, &l));
                if moved {
                    self.windows();
                    self.dirty |= topic::APPS | topic::VIEW;
                } else {
                    self.st.diag_refusal_count += 1;
                    self.say(tr("Windows did not allow it"), "");
                }
            }
            Act::ToggleTopmost(h) => {
                if wins::set_topmost(h, !wins::is_topmost(h)) {
                    self.dirty |= topic::VIEW;
                } else {
                    self.st.diag_refusal_count += 1;
                    self.say(tr("Windows did not allow it"), "");
                }
            }
            Act::MinimizeWindow(h) => {
                let pid = self.window_pid(h);
                if wins::is_window_alive(h) && wins::ProcessActionPolicy::allows_pid(pid) {
                    wins::minimize(h);
                    self.after(Tick::Windows, 120);
                    self.dirty |= topic::APPS | topic::VIEW;
                } else {
                    self.st.diag_refusal_count += 1;
                    self.say(tr("Windows did not allow it"), "");
                }
            }
            Act::MaximizeWindow(h) => {
                if wins::eligible_to_snap(h) {
                    wins::resize(h, true);
                    self.after(Tick::Windows, 120);
                    self.dirty |= topic::APPS | topic::VIEW;
                } else {
                    self.st.diag_refusal_count += 1;
                    self.say(tr("Windows did not allow it"), "");
                }
            }
            Act::ApplyProfile(id) => self.apply_workspace_profile(id, at.monitor),
            Act::SaveProfile(id) => self.save_workspace_profile(id),

            Act::Media(c) => {
                if c == media::Cmd::Toggle {
                    // Do not wait for the player to answer.
                    if let Some(t) = &mut self.st.track {
                        (t.position, t.at, t.playing) = (t.now(), Instant::now(), !t.playing);
                        self.dirty |= topic::MEDIA;
                    }
                }
                let _ = self.to.media.send(c);
            }
            Act::Timer(s) => self.timer(s, false),
            Act::Focus => self.timer(self.st.cfg.home.focus_minutes * 60, true),
            Act::TimerPause => {
                if let Some(t) = &mut self.st.timer {
                    match t.paused.take() {
                        Some(left) => t.ends = Instant::now() + left,
                        None => t.paused = Some(t.left()),
                    }
                }
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }
            Act::TimerStop => {
                self.st.timer = None;
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }

            Act::Tab(t) => {
                self.set_field(None);
                self.st.tab = t;
                self.dirty |= topic::VIEW;
            }
            Act::Paste(id) => self.paste(id),
            Act::StashCopy(id) => self.copy_item(id),
            Act::Sort(s) => self.sort_clips(s),
            Act::Edit(p) => self.draw_on(p),
            Act::StashPin(id) => {
                if let Some(i) = self.st.stash.items.iter_mut().find(|i| i.id == id) {
                    i.pinned ^= true;
                }
                self.forget_pictures(vec![]);
            }
            Act::StashDelete(id) => {
                let gone = self.st.stash.remove(id);
                self.forget_pictures(gone);
            }
            Act::StashClear => {
                let gone = self.st.stash.clear();
                self.forget_pictures(gone);
            }
            Act::TodoDone(i) => {
                if let Some(t) = self.st.todos.get_mut(i) {
                    t.done ^= true;
                }
                self.todos_changed();
            }
            Act::TodoDelete(i) => {
                if i < self.st.todos.len() {
                    self.st.todos.remove(i);
                }
                self.todos_changed();
            }
            Act::Agent(id) => {
                if self.st.toast.as_ref().is_some_and(|t| t.to == To::Thread(id.clone())) {
                    self.st.toast = None;
                    self.dirty |= topic::NOTES;
                }
                if let Some(link) = goat_platform::agents::root().and_then(|r| goat_platform::agents::link(&r, &id)) {
                    self.act(Act::Url(link), at);
                }
            }
            Act::NoteOpen(id) => {
                let note = self.st.notes.iter().find(|n| n.id == id).or(self.st.toast.as_ref().map(|t| &t.note)).cloned();
                self.dismiss(id);
                match note {
                    Some(notify::Note { link: Some(l), .. }) => self.act(Act::Url(l), at),
                    Some(n) if !n.aumid.is_empty() => self.show(&self.st.sender(&n)),
                    _ => {}
                }
            }
            Act::NoteDismiss(id) => self.dismiss(id),
            Act::NotesClear => {
                self.to.notes(notify::Cmd::Clear);
                self.st.notes.clear();
                self.st.toast = None;
                self.dirty |= topic::NOTES;
            }
            Act::CopyCode => {
                if let Some(c) = self.st.code.clone() {
                    if self.copy(&c.digits) {
                        self.st.code = Some(Code { copied: true, until: Instant::now() + Duration::from_millis(1800), ..c });
                        self.dirty |= topic::PILL;
                    }
                }
            }

            Act::Day(d) => {
                self.st.day = d;
                self.dirty |= topic::VIEW;
            }
            Act::Month => {
                self.st.month ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::EventDelete(i) => {
                if i < self.st.own.len() {
                    self.st.own.remove(i);
                }
                self.events_changed();
            }
            Act::Field(f) => self.set_field(Some(f)),
            Act::Submit(f) => self.submit(f),
            Act::Result(i) => {
                if let Some(h) = self.st.results.get(i).cloned() {
                    self.act(h.act, at);
                }
            }

            Act::Session(s) => {
                self.close(false);
                self.save();
                match s {
                    Session::Lock => util::session::lock(),
                    Session::Sleep => util::session::sleep(),
                    Session::SignOut => util::session::sign_out(),
                    Session::Restart => util::session::restart(),
                    Session::ShutDown => util::session::shut_down(),
                }
            }

            Act::Wifi(on) => {
                self.st.net.wifi = Some(on);
                let _ = self.to.net.send(net::Cmd::WifiPower(on));
                if on {
                    self.after(Tick::Rescan, 0);
                }
                self.dirty |= topic::NET;
            }
            Act::RefreshWifi => self.after(Tick::Rescan, 0),
            Act::Bluetooth(on) => {
                self.st.net.bluetooth = Some(on);
                let _ = self.to.net.send(net::Cmd::BluetoothPower(on));
                self.dirty |= topic::NET;
            }
            Act::Connect(ssid, ask) => {
                if ask {
                    self.st.drafts.insert(Field::WifiPassword, TextBox::default());
                    self.st.wifi_ask = Some(ssid);
                    self.set_field(Some(Field::WifiPassword));
                    self.dirty |= topic::VIEW;
                } else {
                    self.st.wifi_ask = None;
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, None));
                }
            }
            Act::Disconnect => {
                let _ = self.to.net.send(net::Cmd::Disconnect);
            }
            Act::Output(id) => {
                self.st.sound.device.clone_from(&id);
                let _ = self.to.audio.send(audio::Cmd::Device(id));
                self.dirty |= topic::SOUND;
            }
            Act::Mixer => {
                self.st.mixer ^= true;
                let _ = self.to.audio.send(audio::Cmd::Watch(self.st.mixer));
                self.dirty |= topic::SOUND;
            }
            Act::Mute => {
                self.st.sound.muted ^= true;
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.dirty |= topic::SOUND;
            }
            Act::MuteApp(exe, on) => {
                for s in self.st.sound.sessions.iter_mut().filter(|s| s.exe == exe) {
                    s.muted = on;
                }
                let _ = self.to.audio.send(audio::Cmd::SessionMute(exe, on));
                self.dirty |= topic::SOUND;
            }
            Act::Mode(m) => {
                self.st.mode = Some(m);
                let _ = self.to.power.send(power::Pick::Mode(m));
                self.dirty |= topic::POWER;
            }
            Act::Plan(id) => {
                self.st.plans.iter_mut().for_each(|p| p.active = p.id == id);
                let _ = self.to.power.send(power::Pick::Plan(id));
                self.dirty |= topic::POWER;
            }

            Act::Tray(i) => {
                let again = self.tray_click.take().is_some_and(|(k, t)| k == i && t.elapsed() < tray::double_click_time());
                if !again {
                    self.tray_click = Some((i, Instant::now()));
                    self.later(Tick::TrayClick, tray::double_click_time().as_millis() as u64);
                }
                self.tray_icon(i, at, if again { tray::Click::Double } else { tray::Click::Left });
            }
            Act::TrayMenu(i) => self.tray_icon(i, at, tray::Click::Right),

            Act::Wallpaper(p) => util::thread("set wallpaper", move || {
                wallpaper::set(&p);
            }),
            Act::ScreenDay(d) => {
                self.st.screen_day = d.clamp(-59, 0);
                self.dirty |= topic::VIEW | topic::SCREEN;
            }
            Act::Url(u) => {
                self.expect();
                self.close(false);
                let shot = u.starts_with("ms-screenclip:");
                util::thread("open", move || {
                    if shot {
                        // Our own panel should not be in the picture.
                        std::thread::sleep(Duration::from_millis(350));
                    }
                    util::open(&u);
                });
            }
            Act::Reveal(p) => {
                self.expect();
                self.close(false);
                util::thread("open", move || util::reveal(&p));
            }
            Act::Copy(t) => {
                if self.copy(&t) {
                    self.close(true);
                    self.say(tr("Copied"), &t);
                }
            }
            Act::Town(t) => {
                self.st.drafts.insert(Field::Town, TextBox::default());
                self.set_field(None);
                self.set(|c| c.weather.town = Some(t));
            }
            Act::Set(f) => self.set(|c| f(c)),
            Act::Autostart(on) => {
                if let Err(e) = crate::install::set_autostart(on) {
                    self.say(tr("That did not work"), &e.message());
                }
                self.st.autostart = crate::install::autostart();
                self.dirty |= topic::VIEW;
            }
            Act::Claude(to) => {
                let done = if to == Claude::Code { crate::install::claude_setup() } else { crate::install::claude_undo() };
                match &done {
                    Ok(()) if to == Claude::Code => self.say("Claude Code", tr("Connected. The limits appear after its next answer.")),
                    Ok(()) => {}
                    Err(e) => self.say(tr("That did not work"), e),
                }
                if done.is_ok() || to == Claude::Off {
                    self.set(|c| c.ai.claude = to != Claude::Off);
                }
                self.after(Tick::Limits, 0);
                self.st.claude_ready = crate::install::claude_ready();
                self.dirty |= topic::VIEW | topic::LIMITS;
            }
            Act::IslandSet(table, key, value) => match goat_island::save_island_setting(table, key, &value) {
                Ok(snap) => {
                    self.st.island_cfg = snap;
                    self.dirty |= topic::VIEW;
                }
                Err(e) => self.say(tr("That did not work"), &e),
            },
            Act::IslandTogglePanel(panel) => match goat_island::toggle_island_panel(panel) {
                Ok(snap) => {
                    self.st.island_cfg = snap;
                    self.dirty |= topic::VIEW;
                }
                Err(e) => self.say(tr("That did not work"), &e),
            },
            Act::IslandSection(sec) => {
                self.st.island_section = sec;
                self.dirty |= topic::VIEW;
            }
            Act::ExitSafeMode => self.exit_safe_mode(),
            Act::PauseClipboard => {
                crate::clips::clipboard_sync().set_paused(true);
                self.sync_clipboard_policy();
                self.dirty |= topic::VIEW | topic::PRIVACY;
            }
            Act::ResumeClipboard => {
                crate::clips::clipboard_sync().set_paused(false);
                self.sync_clipboard_policy();
                self.dirty |= topic::VIEW | topic::PRIVACY;
            }
            Act::ArmPurgeLegacyClipboard(arm) => {
                self.st.confirm_purge_legacy = arm.then(Instant::now);
                self.dirty |= topic::VIEW;
            }
            Act::PurgeLegacyClipboard => self.purge_legacy_private_clipboard(),
            Act::ArmClearScreenTime(arm) => {
                self.st.confirm_clear_screen_time = arm.then(Instant::now);
                self.dirty |= topic::VIEW;
            }
            Act::ClearScreenTime => self.clear_screen_time(),
            Act::ArmClearCache(arm) => {
                self.st.confirm_clear_cache = arm.then(Instant::now);
                self.dirty |= topic::VIEW;
            }
            Act::ClearCache => self.clear_cached_data(),
            Act::CopyDiagnostics => {
                let report = self.st.redacted_diagnostics();
                if self.copy(&report) {
                    self.say(tr("Diagnostics"), tr("Copied redacted diagnostics"));
                } else {
                    self.say(tr("Diagnostics"), tr("That did not work"));
                }
            }
            Act::OpenSettingsUri(uri) => {
                if is_allowed_settings_uri(&uri) {
                    self.expect();
                    self.close(false);
                    util::thread("open-settings", move || {
                        util::open(&uri);
                    });
                } else {
                    self.st.diag_refusal_count += 1;
                    self.say(tr("Windows did not allow it"), "");
                }
            }
            Act::Update => {
                if let (Some(r), false) = (self.st.update.newer().cloned(), self.st.update.busy()) {
                    self.st.update.stage = Stage::Fetching(0.0);
                    self.dirty |= topic::UPDATE;
                    crate::update::fetch(&self.link, r, self.run.trial);
                }
            }
            Act::ColorPicker => {
                self.close(false);
                crate::pick::colour(&self.link);
            }
            Act::Quit => self.quit(),
            Act::RestartExplorer => util::thread("explorer", || {
                let mut pids: Vec<u32> = taskbar::explorer_bars().into_iter().map(wins::pid).collect();
                pids.dedup();
                for p in pids {
                    wins::end(p);
                }
                // Windows usually starts it again by itself.
                std::thread::sleep(Duration::from_secs(3));
                if taskbar::explorer_bars().is_empty() {
                    util::run("explorer.exe", "", false);
                }
            }),
        }
    }

    fn windows_of(&self, id: &str, monitor: isize) -> Vec<isize> {
        self.st.windows_on(id, monitor).iter().map(|w| w.hwnd).collect()
    }
    fn window_pid(&self, h: isize) -> u32 {
        self.st.wins.iter().find(|w| w.hwnd == h).map(|w| w.pid).filter(|&p| p != 0).unwrap_or_else(|| wins::pid(util::hwnd(h)))
    }
    pub fn snap_window_to_preset(&mut self, h: isize, preset: goat_core::layout::SnapPreset, fallback_mon: isize) -> bool {
        if !wins::eligible_to_snap(h) {
            return false;
        }
        let mon_id = self
            .st
            .wins
            .iter()
            .find(|w| w.hwnd == h)
            .map(|w| w.monitor)
            .filter(|&m| m != 0)
            .unwrap_or_else(|| if fallback_mon != 0 { fallback_mon } else { self.here() });
        let mon = self
            .screens
            .iter()
            .map(|s| &s.m)
            .chain(self.st.monitors.iter())
            .find(|m| m.id == mon_id)
            .or_else(|| self.screens.first().map(|s| &s.m))
            .or_else(|| self.st.monitors.first())
            .cloned();
        let monitor_scale = mon.as_ref().map_or(1.0, |m| m.scale);
        let work_area = taskbar::work_area(mon_id)
            .map(|(l, t, r, b)| rect(l as f32, t as f32, (r - l) as f32, (b - t) as f32))
            .or_else(|| mon.as_ref().map(|m| rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32)));
        let Some(work_area) = work_area else {
            return false;
        };
        let target_seen = goat_core::layout::snap_rect(work_area, goat_core::layout::SnapGridSpec::new(preset, 8.0, monitor_scale));
        let Some((pre_seen, applied_seen)) = wins::snap_window(h, target_seen) else {
            return false;
        };
        let pid = self.window_pid(h);
        if let Some(ident) = util::process_identity(pid) {
            self.st.snap_undo.push(h, ident.pid, ident.create_time, pre_seen, applied_seen);
        }
        true
    }
    fn resolve_profile_app_id(&self, app_id: &str) -> String {
        if self.st.app(app_id).is_some() {
            return app_id.to_string();
        }
        if let Some(app) = self.st.apps.iter().find(|a| profile_app_matches(app_id, &a.target) || profile_app_matches(app_id, &a.id)) {
            return app.id.clone();
        }
        app_id.to_string()
    }
    fn apply_workspace_profile(&mut self, id: String, monitor: isize) {
        self.windows();
        let mut running_app_ids = Vec::new();
        for w in &self.st.wins {
            if let Some(o) = self.st.owner.get(&w.hwnd).filter(|s| !s.is_empty()) {
                running_app_ids.push(o.clone());
            }
            if !w.aumid.is_empty() {
                running_app_ids.push(w.aumid.clone());
            }
            if !w.exe.is_empty() {
                running_app_ids.push(w.exe.clone());
            }
        }
        let Some(plan) = self.st.profiles.restore_plan(&id, &running_app_ids) else {
            return;
        };
        if plan.theme.is_some() || plan.performance.is_some() || plan.focus_minutes.is_some() {
            let (theme, perf, focus) = (plan.theme, plan.performance, plan.focus_minutes);
            self.set(move |c| {
                if let Some(t) = theme {
                    c.look.theme = t;
                }
                if let Some(p) = perf {
                    c.performance.profile = p;
                }
                if let Some(m) = focus {
                    c.home.focus_minutes = m;
                }
            });
        }
        for app_id in plan.apps_to_launch {
            if store::valid_profile_app_id(&app_id) {
                let target = self.resolve_profile_app_id(&app_id);
                self.launch(target, false);
            }
        }
        if self.panel() == Some(&What::Start) {
            self.close(false);
        }
        for slot in &plan.snap_slots {
            if let Some(preset) = slot.parsed_preset() {
                let matching: Vec<isize> = self
                    .st
                    .wins
                    .iter()
                    .filter(|w| {
                        let owner = self.st.owner.get(&w.hwnd).map(String::as_str).unwrap_or("");
                        profile_app_matches(&slot.app_id, owner)
                            || profile_app_matches(&slot.app_id, &w.aumid)
                            || profile_app_matches(&slot.app_id, &w.exe)
                    })
                    .map(|w| w.hwnd)
                    .collect();
                for hwnd in matching {
                    let _ = self.snap_window_to_preset(hwnd, preset, monitor);
                }
            }
        }
        self.st.profiles.active = Some(id);
        let _ = self.st.profiles.save_to(&util::data_dir());
        self.dirty |= topic::VIEW | topic::APPS;
    }
    fn save_workspace_profile(&mut self, id: String) {
        self.windows();
        let mut apps: Vec<String> = Vec::new();
        for w in &self.st.wins {
            let candidate = self
                .st
                .owner
                .get(&w.hwnd)
                .filter(|s| !s.is_empty())
                .cloned()
                .unwrap_or_else(|| w.exe.clone());
            if store::valid_profile_app_id(&candidate) && !apps.iter().any(|a| a.eq_ignore_ascii_case(&candidate)) {
                apps.push(candidate);
            }
        }
        let profile = if let Some(existing) = self.st.profiles.get(&id).cloned() {
            store::WorkspaceProfile { apps, ..existing }
        } else {
            store::WorkspaceProfile {
                id: id.clone(),
                name: id.clone(),
                apps,
                snap_slots: Vec::new(),
                theme: Some(self.st.cfg.look.theme),
                performance: Some(self.st.cfg.performance.profile),
                focus_minutes: Some(self.st.cfg.home.focus_minutes),
            }
        };
        if self.st.profiles.upsert(profile).is_ok() {
            self.st.profiles.active = Some(id);
            if self.st.profiles.save_to(&util::data_dir()).is_err() {
                self.say(tr("That did not work"), "");
            }
            self.dirty |= topic::VIEW;
        } else {
            self.say(tr("That did not work"), "");
        }
    }
    /// A click on an app: start it, bring it forward, put it away, or go to its next window.
    fn app(&mut self, id: &str, monitor: isize) {
        let w = self.windows_of(id, monitor);
        let front = w.iter().position(|h| *h == self.st.active);
        let away = front.is_some_and(|i| self.st.wins.iter().any(|x| x.hwnd == w[i] && x.minimized));
        let Some(first) = w.first().copied() else {
            return self.launch(id.to_string(), false);
        };
        match front.filter(|_| !away) {
            Some(i) if w.len() == 1 => {
                self.close(false);
                self.poke(id, Poke::Dip);
                wins::minimize(w[i]);
            }
            Some(_) => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                // The one at the very back comes next, so clicking again goes through all of them.
                wins::activate(*w.last().unwrap());
            }
            None => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                wins::activate(first);
            }
        }
    }
    /// A click on something an app said: bring it forward. Unlike a click on its icon, this never puts it away.
    fn show(&mut self, id: &str) {
        // On whatever screen it is.
        let all: Vec<isize> = self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd).is_some_and(|o| o == id)).map(|w| w.hwnd).collect();
        let Some(w) = goat_core::tasks::to_show(&all, self.st.active) else {
            return self.launch(id.to_string(), false);
        };
        self.close(false);
        self.poke(id, Poke::Hop(STEP));
        wins::activate(w);
    }
    fn launch(&mut self, id: String, admin: bool) {
        self.expect();
        self.close(false);
        self.starts(&id);
        util::thread("launch", move || {
            apps::launch(&id, admin);
        });
    }
    fn timer(&mut self, secs: i64, focus: bool) {
        self.st.timer = Some(Timer { total: secs, ends: Instant::now() + Duration::from_secs(secs.max(1) as u64), paused: None, focus });
        self.cancel(Tick::Second);
        self.dirty |= topic::TIMER;
        if self.panel() == Some(&What::Start) {
            self.close(true);
        }
    }
    fn dismiss(&mut self, id: u32) {
        if id != 0 {
            self.to.notes(notify::Cmd::Remove(id));
            self.st.notes.retain(|n| n.id != id);
        }
        if self.st.toast.as_ref().is_some_and(|t| t.note.id == id) {
            self.st.toast = None;
        }
        self.dirty |= topic::NOTES;
    }
    fn tray_icon(&mut self, i: usize, at: At, c: tray::Click) {
        // Keyboard users can have their pointer on an entirely different monitor.
        if let (Some(t), Some(screen)) = (self.st.tray.get(i).cloned(), self.screen(at.monitor)) {
            let point = |x: f32, y: f32| (screen.m.x + (x * screen.scale).round() as i32, screen.m.y + (y * screen.scale).round() as i32);
            let (x, y) = point(at.x, at.y);
            let ((left, top), (right, bottom)) = (point(at.from.x, at.from.y), point(at.from.right(), at.from.bottom()));
            // Some programs open their menu with the left button too.
            if c == tray::Click::Right || self.shown.panel.is_none() {
                self.begin_tray_menu(screen.input, t.hwnd, tray::owner_pid(&t));
            }
            tray::click(&t, c, x, y, RECT { left, top, right, bottom });
        }
    }
    pub fn copy(&self, t: &str) -> bool {
        // Automatic checks leave the user's clipboard alone.
        if self.run.hands_off {
            return true;
        }
        clipboard::write(self.link_host(), &clipboard::Clip::Text(t.into()))
    }
    fn todos_changed(&mut self) {
        self.unsaved.todos = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::LISTS;
    }
    fn events_changed(&mut self) {
        self.unsaved.own = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::AGENDA;
    }

    /// Enter in a field, or the button next to it.
    pub fn submit(&mut self, f: Field) {
        let text = self.st.draft(f).trim().to_string();
        let clear = |a: &mut App| {
            a.st.drafts.insert(f, TextBox::default());
            a.dirty |= topic::EDIT;
        };
        match f {
            Field::Search | Field::Filter | Field::Clips => {}
            Field::Todo | Field::Agenda => {
                let today = self.st.today();
                // On another day's page a day has to be named only to mean a different one.
                let page = if f == Field::Agenda { self.st.day } else { today };
                let Some(e) = quickadd::parse(&text, today, page) else { return };
                let day = e.day;
                match (f, e.minutes) {
                    (Field::Todo, None) => {
                        self.st.todos.push(Todo { text: e.title, done: false, day });
                        self.todos_changed();
                    }
                    (_, m) => {
                        self.st.own.push(OwnEvent { title: e.title, start: day.at(m.unwrap_or(0)) });
                        self.events_changed();
                        if f == Field::Todo {
                            self.st.day = day;
                        }
                    }
                }
                clear(self);
            }
            Field::Timer => {
                if let Some(s) = quickadd::duration(&text) {
                    clear(self);
                    self.set_field(None);
                    self.timer(s, false);
                }
            }
            Field::WifiPassword => {
                if let Some(ssid) = self.st.wifi_ask.take() {
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, Some(self.st.draft(f).to_string())));
                }
                clear(self);
                self.set_field(None);
                self.dirty |= topic::VIEW;
            }
            Field::Town => {
                if let Some(t) = self.st.towns.first().cloned() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| c.weather.town = Some(t));
                }
            }
            Field::Calendar => {
                let url = text.replacen("webcal://", "https://", 1);
                if url.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if url.starts_with("https://") {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.feeds.calendars.contains(&url) {
                            c.feeds.calendars.push(url)
                        }
                    });
                }
            }
            Field::Limits => {
                // Explorer copies paths in quotes.
                let from = text.trim().trim_matches('"').to_string();
                if from.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if from.starts_with("https://") || std::path::Path::new(&from).is_file() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.ai.sources.contains(&from) {
                            c.ai.sources.push(from)
                        }
                    });
                } else if !from.is_empty() {
                    self.say(tr("There is no such file"), &from);
                }
            }
            Field::Name | Field::Font | Field::Github => self.set_field(None),
        }
    }
    /// Fields that hold a setting take effect when they are left.
    pub fn commit_field(&mut self) {
        let Some(f) = self.st.field else { return };
        let t = self.st.draft(f).trim().to_string();
        match f {
            Field::Name => self.set(|c| c.general.name = t),
            Field::Font => self.set(|c| c.look.font = t),
            Field::Github => {
                // A pasted address of the profile is fine too.
                let name = t.trim_end_matches('/').rsplit(['/', '@']).next().unwrap_or("").to_string();
                self.set(|c| c.feeds.github = name)
            }
            _ => {}
        }
    }

    /// The colour under the pointer, and the click that takes it.
    pub fn picked(&mut self, p: Option<(goat_core::color::Color, i32, i32, bool)>) {
        self.shown.picker = None;
        self.dirty |= topic::VIEW;
        let Some((c, x, y, taken)) = p else { return };
        let hex = c.hex();
        if taken {
            self.copy(&hex);
            self.keep(StashKind::Text(hex.clone()));
            self.say(tr("Copied"), &hex);
        } else {
            self.cursor_tip(hex, x, y);
        }
    }

    /// To-dos ticked off before today have done their duty.
    pub fn tidy(&mut self) {
        let today = self.st.today();
        self.st.todos.retain(|t| !(t.done && t.day < today));
        let old = self.st.now - 90 * 86400;
        self.st.own.retain(|e| e.start > old);
    }
}

fn profile_app_matches(slot_id: &str, candidate: &str) -> bool {
    if candidate.is_empty() {
        return false;
    }
    if slot_id.eq_ignore_ascii_case(candidate) {
        return true;
    }
    let s_low = slot_id.to_ascii_lowercase();
    let c_low = candidate.to_ascii_lowercase();
    if s_low.ends_with(".exe") && c_low.ends_with(".exe") {
        let s_file = s_low.rsplit(['\\', '/']).next().unwrap_or(&s_low);
        let c_file = c_low.rsplit(['\\', '/']).next().unwrap_or(&c_low);
        let s_bare = !s_low.contains(['\\', '/']);
        let c_bare = !c_low.contains(['\\', '/']);
        return (s_bare || c_bare) && s_file == c_file;
    }
    false
}

fn can_move_window_to_monitor(h: isize, pid: u32) -> bool {
    wins::is_window_alive(h) && !wins::shell_overlay(h) && wins::ProcessActionPolicy::allows_pid(pid)
}

fn end_process_safely(pid: u32) -> bool {
    let Some(identity) = util::process_identity(pid) else {
        return false;
    };
    if !wins::ProcessActionPolicy::allows_identity(identity) {
        return false;
    }
    wins::end_verified(identity)
}

/// S20 allowlist for Windows Settings URIs opened by Quick Controls and Privacy Center.
pub fn is_allowed_settings_uri(uri: &str) -> bool {
    if uri == "ms-settings:" || uri == "ms-settings-connectabledevices:devicediscovery" {
        return true;
    }
    if let Some(page) = uri.strip_prefix("ms-settings:") {
        return !page.is_empty() && page.len() <= 64 && page.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use goat_core::support::{ControlKind, LOCATION_SETTINGS_URI};

    #[test]
    fn settings_uri_allowlist_accepts_documented_pages_and_rejects_unsafe_uris() {
        assert!(is_allowed_settings_uri("ms-settings:"));
        assert!(is_allowed_settings_uri(LOCATION_SETTINGS_URI));
        assert!(is_allowed_settings_uri("ms-settings:privacy-notifications"));
        assert!(is_allowed_settings_uri("ms-settings:notifications"));
        assert!(is_allowed_settings_uri("ms-settings:powersleep"));
        assert!(is_allowed_settings_uri("ms-settings:network"));
        for kind in ControlKind::ALL {
            assert!(is_allowed_settings_uri(kind.fallback_uri()), "{kind:?}: {}", kind.fallback_uri());
        }

        for bad in [
            "",
            "ms-settings: ",
            "ms-settings:../system32",
            "ms-settings:network;calc.exe",
            "ms-settings:network calc",
            "ms-settings:network?arg=1",
            "http://example.com",
            "https://example.com",
            "file:///C:/Windows/System32/cmd.exe",
            "ms-msdt:/id",
            "powershell.exe",
        ] {
            assert!(!is_allowed_settings_uri(bad), "{bad:?} must be rejected");
        }
    }

    #[test]
    fn move_to_monitor_gate_rejects_invalid_and_disallowed_targets() {
        assert!(!can_move_window_to_monitor(0, 0));
        assert!(!can_move_window_to_monitor(0, std::process::id()));
        assert!(!can_move_window_to_monitor(1, 0));
        assert!(!can_move_window_to_monitor(1, 4));
    }
}
