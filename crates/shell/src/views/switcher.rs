//! Alt+Tab (Switcher 2.0) and Mission Control: live pictures of windows, numbered, grouped, and filtered by typing.
use crate::state::*;
use crate::ui::*;
use goat_core::i18n::tr;
use goat_core::tasks::window_group_key;
use goat_core::{rect, Rect};

const PAD: f32 = 16.0;
const HEAD: f32 = 32.0;
const MC_TOP: f32 = 30.0;
const MC_GROUP_HEAD: f32 = 26.0;
const MC_GROUP_GAP: f32 = 10.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorGroup {
    pub monitor: isize,
    pub label: String,
    pub windows: Vec<isize>,
}

/// Groups `st.switch` windows by monitor and clusters them by normalized app group key (`window_group_key`),
/// preserving MRU order across monitors and groups.
pub fn mission_control_groups(st: &State) -> Vec<MonitorGroup> {
    let mut ordered_monitors: Vec<isize> = Vec::new();
    for m in &st.monitors {
        if st.switch.iter().any(|h| st.wins.iter().any(|w| w.hwnd == *h && w.monitor == m.id)) && !ordered_monitors.contains(&m.id) {
            ordered_monitors.push(m.id);
        }
    }
    for hwnd in &st.switch {
        if let Some(w) = st.wins.iter().find(|w| w.hwnd == *hwnd) {
            if !ordered_monitors.contains(&w.monitor) {
                ordered_monitors.push(w.monitor);
            }
        }
    }

    let mut groups = Vec::with_capacity(ordered_monitors.len());
    for (idx, monitor) in ordered_monitors.into_iter().enumerate() {
        let mut group_order: Vec<String> = Vec::new();
        let mut by_key: Vec<(String, Vec<isize>)> = Vec::new();
        for hwnd in &st.switch {
            let Some(w) = st.wins.iter().find(|w| w.hwnd == *hwnd && w.monitor == monitor) else { continue };
            let key = window_group_key(&w.aumid, &w.exe);
            let bucket_key = if key.is_empty() { format!("hwnd:{hwnd}") } else { key };
            if let Some(pos) = group_order.iter().position(|k| k == &bucket_key) {
                by_key[pos].1.push(*hwnd);
            } else {
                group_order.push(bucket_key.clone());
                by_key.push((bucket_key, vec![*hwnd]));
            }
        }
        let windows: Vec<isize> = by_key.into_iter().flat_map(|(_, ws)| ws).collect();
        let label = format!("{} {}", tr("Display"), idx + 1);
        groups.push(MonitorGroup { monitor, label, windows });
    }
    groups
}

/// Resolves the next selected index in `switch_hwnds` when stepping by `delta` in visual `spots_hwnds` order.
pub fn resolve_switcher_step(spots_hwnds: &[isize], switch_hwnds: &[isize], current_selected: usize, delta: isize) -> usize {
    let n = switch_hwnds.len();
    if n == 0 {
        return 0;
    }
    let current_selected = current_selected.min(n - 1);
    if !spots_hwnds.is_empty() {
        let current_hwnd = switch_hwnds[current_selected];
        if let Some(pos) = spots_hwnds.iter().position(|&h| h == current_hwnd) {
            let next_pos = (pos as isize + delta).rem_euclid(spots_hwnds.len() as isize) as usize;
            let target_hwnd = spots_hwnds[next_pos];
            if let Some(idx) = switch_hwnds.iter().position(|&h| h == target_hwnd) {
                return idx;
            }
        }
    }
    (current_selected as isize + delta).rem_euclid(n as isize) as usize
}

/// Resolves the target index in `switch_hwnds` when navigating vertically (`dy < 0` up, `dy > 0` down)
/// across visually laid-out `(hwnd, rect)` switcher spots.
pub fn resolve_mission_control_vertical(spots: &[(isize, Rect)], switch_hwnds: &[isize], current_selected: usize, dy: f32) -> Option<usize> {
    let current_hwnd = switch_hwnds.get(current_selected).copied()?;
    let here = spots.iter().find(|(h, _)| *h == current_hwnd)?.1;
    let (target_hwnd, _) = spots
        .iter()
        .filter(|(_, r)| (r.y - here.y) * dy > 1.0)
        .min_by(|a, b| {
            let d = |r: &Rect| (r.y - here.y).abs() * 10.0 + (r.cx() - here.cx()).abs();
            d(&a.1).total_cmp(&d(&b.1))
        })?;
    switch_hwnds.iter().position(|h| h == target_hwnd)
}

/// Columns and tile size for `n` windows on this screen.
fn grid(n: usize, ctx: Ctx) -> (usize, f32, f32) {
    let n = n.max(1);
    let room = (ctx.w * 0.86 - 2.0 * PAD, ctx.h * 0.74 - 2.0 * PAD);
    let tile = |cols: usize| (room.0 / cols as f32).min(330.0).min((room.1 / n.div_ceil(cols) as f32 - HEAD) * 1.6);
    // As big as possible while everything fits. Several ways to do that: rather wide than tall, and full rows.
    let most = (1..=n.min(9)).map(tile).fold(0.0, f32::max);
    let shape = |cols: usize| {
        let rows = n.div_ceil(cols);
        let wide = cols as f32 * most / (rows as f32 * (most / 1.6 + HEAD));
        (wide / 2.2).ln().abs() + 0.3 * (cols * rows - n) as f32
    };
    let cols = (1..=n.min(9)).filter(|c| tile(*c) > most - 0.5).min_by(|a, b| shape(*a).total_cmp(&shape(*b))).unwrap_or(1);
    (cols, most, most / 1.6 + HEAD)
}

/// Column and row of the `i`th of `n` windows. A last row that is not full stands in the middle.
fn cell(i: usize, n: usize, cols: usize) -> (f32, f32) {
    let row = i / cols;
    let free = cols - (n - row * cols).min(cols);
    ((i % cols) as f32 + free as f32 / 2.0, row as f32)
}

fn mc_grid(groups: &[MonitorGroup], ctx: Ctx, filter_h: f32) -> (f32, usize, f32, f32) {
    let panel_w = (ctx.w * 0.88).clamp(440.0, 1280.0).min((ctx.w - 24.0).max(260.0));
    let inner_w = (panel_w - 2.0 * PAD).max(200.0);
    let max_n = groups.iter().map(|g| g.windows.len()).max().unwrap_or(1).max(1);
    let mut cols = (inner_w / 240.0).floor().clamp(1.0, 5.0) as usize;
    cols = cols.min(max_n.max(2)).max(1);

    let avail_h = (ctx.h * 0.84 - 2.0 * PAD - MC_TOP - filter_h).max(140.0);
    let overhead: f32 = groups.len() as f32 * MC_GROUP_HEAD + groups.len().saturating_sub(1) as f32 * MC_GROUP_GAP;
    let total_rows: usize = groups.iter().map(|g| g.windows.len().max(1).div_ceil(cols)).sum();
    let row_budget = ((avail_h - overhead) / total_rows.max(1) as f32).max(90.0);
    let tile_w = (inner_w / cols as f32).min(300.0).min((row_budget - HEAD).max(40.0) * 1.6);
    let tile_h = (tile_w / 1.6 + HEAD).max(90.0);
    (panel_w, cols, tile_w, tile_h)
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let n = st.switch.len();
    let filter = if st.draft(Field::Filter).is_empty() { 0.0 } else { 40.0 };
    if st.switcher_mode == SwitcherMode::MissionControl {
        if n == 0 {
            return (440.0, 150.0 + MC_TOP + filter);
        }
        let groups = mission_control_groups(st);
        let (panel_w, cols, _, tile_h) = mc_grid(&groups, ctx, filter);
        let total_rows: usize = groups.iter().map(|g| g.windows.len().max(1).div_ceil(cols)).sum();
        let groups_h = groups.len() as f32 * MC_GROUP_HEAD
            + groups.len().saturating_sub(1) as f32 * MC_GROUP_GAP
            + total_rows as f32 * tile_h;
        return (panel_w, (2.0 * PAD + MC_TOP + filter + groups_h).min(ctx.h * 0.88));
    }
    if n == 0 {
        return (380.0, 130.0 + filter);
    }
    let (cols, w, h) = grid(n, ctx);
    ((cols as f32 * w + 2.0 * PAD).max(260.0), n.div_ceil(cols) as f32 * h + 2.0 * PAD + filter)
}

fn draw_tile(ui: &mut Ui, r: Rect, hwnd: isize, index_in_switch: Option<usize>, thumb_cap: usize) {
    let (st, c) = (ui.st, ui.c);
    let Some(win) = st.wins.iter().find(|x| x.hwnd == hwnd) else { return };
    let id = st.owner.get(&hwnd).cloned().unwrap_or_default();
    let on = index_in_switch.is_some_and(|i| i == st.selected);
    if on {
        ui.out.ring = Some((r, 16.0));
    }
    let s = ui.spot(r, &win.title, 16.0, Act::Window(hwnd));
    s.role = Role::Radio(on);
    s.glow = None;
    s.alt = Act::WindowPalette(hwnd);

    let mut t = rect(r.x + 10.0, r.y + 5.0, r.w - 14.0, 22.0);
    ui.picture(&IconRef::App(id.clone()), t.cut_left(18.0).center(17.0, 17.0));
    t.cut_left(7.0);
    if let Some(i) = index_in_switch.filter(|&i| i < 9) {
        ui.center(&(i + 1).to_string(), t.cut_right(18.0), 11.0, 600, c.faint);
    }
    let off_current = st.window_virtual_desktops.get(&hwnd) == Some(&false);
    if off_current && t.w > 96.0 {
        let badge_label = tr("Other desktop");
        let bw = (ui.p.measure(badge_label, 10.0, 600) + 12.0).min(t.w * 0.45);
        let badge = t.cut_right(bw).inset(0.0, 2.0);
        t.cut_right(4.0);
        ui.p.fill(badge, 6.0, c.track);
        ui.center(badge_label, badge, 10.0, 600, c.dim);
    }
    ui.text(&win.title, t, 12.0, if on { 600 } else { 400 }, if on { c.text } else { c.dim });

    let shot = rect(r.x + 7.0, r.y + 30.0, r.w - 14.0, r.h - 37.0);
    ui.p.fill(shot, 11.0, c.card);
    if st.protected_windows.contains(&hwnd) {
        let mid = shot.center(shot.w - 16.0, 44.0);
        ui.p.icon(g::SHIELD, rect(mid.x, mid.y, mid.w, 24.0), 20.0, c.dim);
        ui.center(tr("Protected"), rect(mid.x, mid.y + 25.0, mid.w, 18.0), 11.5, 600, c.faint);
        return;
    }
    if win.minimized {
        // The window manager keeps the last picture of it, which covers this. One that was never open has none.
        ui.picture(&IconRef::App(id), shot.center(48.0, 48.0));
    }
    if ui.out.thumbs.len() < thumb_cap {
        ui.out.thumbs.push((hwnd, shot));
    }
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let thumb_cap = st.adaptive_budget().thumbnail_cache_cap;
    let has_filter = !st.draft(Field::Filter).is_empty();

    if st.switcher_mode == SwitcherMode::MissionControl {
        let mut head = a.cut_top(MC_TOP);
        ui.p.icon(g::APPS, head.cut_left(22.0), 15.0, c.accent);
        head.cut_left(6.0);
        ui.text(tr("Mission control"), head, 14.0, 600, c.text);
        if has_filter {
            let mut f = a.cut_top(34.0);
            a.cut_top(6.0);
            ui.p.icon(g::SEARCH, f.cut_left(28.0), 14.0, c.dim);
            ui.edit(f, Field::Filter, tr("Filter windows"), 14.0);
        }
        if st.switch.is_empty() {
            return ui.empty(a, g::WINDOW, tr("No windows"), if has_filter { tr("Nothing matches") } else { "" });
        }
        let groups = mission_control_groups(st);
        let filter_h = if has_filter { 40.0 } else { 0.0 };
        let (_, cols, tile_w, tile_h) = mc_grid(&groups, ui.ctx, filter_h);
        for (gi, group) in groups.iter().enumerate() {
            if gi > 0 {
                a.cut_top(MC_GROUP_GAP);
            }
            let mut gh = a.cut_top(MC_GROUP_HEAD);
            ui.p.icon(g::SCREEN, gh.cut_left(20.0), 13.0, c.dim);
            gh.cut_left(6.0);
            ui.text(&group.label, gh, 12.5, 600, c.dim);
            let rows = group.windows.len().max(1).div_ceil(cols);
            let body = a.cut_top(rows as f32 * tile_h);
            let left = body.cx() - (group.windows.len().min(cols) as f32 * tile_w) / 2.0;
            for (local_i, &hwnd) in group.windows.iter().enumerate() {
                let row = local_i / cols;
                let row_count = (group.windows.len() - row * cols).min(cols);
                let row_left = body.cx() - (row_count as f32 * tile_w) / 2.0;
                let col_x = (local_i % cols) as f32 * tile_w;
                let _ = left;
                let r = rect(row_left + col_x, body.y + row as f32 * tile_h, tile_w, tile_h).inset(4.0, 4.0);
                let switch_idx = st.switch.iter().position(|h| *h == hwnd);
                draw_tile(ui, r, hwnd, switch_idx, thumb_cap);
            }
        }
        return;
    }

    if has_filter {
        let mut f = a.cut_top(34.0);
        a.cut_top(6.0);
        ui.p.icon(g::SEARCH, f.cut_left(28.0), 14.0, c.dim);
        ui.edit(f, Field::Filter, "", 14.0);
    }
    if st.switch.is_empty() {
        return ui.empty(a, g::WINDOW, tr("No windows"), if has_filter { tr("Nothing matches") } else { "" });
    }
    let (cols, w, h) = grid(st.switch.len(), ui.ctx);
    let left = a.cx() - cols as f32 * w / 2.0;
    for (i, hwnd) in st.switch.iter().enumerate() {
        let (x, y) = cell(i, st.switch.len(), cols);
        let r = rect(left + x * w, a.y + y * h, w, h).inset(4.0, 4.0);
        draw_tile(ui, r, *hwnd, Some(i), thumb_cap);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn minimized_windows_have_a_picture_too() {
        let shown = crate::ui::with_test_gfx(|gfx| {
            let look = goat_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
            let mut st = State::new(Default::default(), look);
            for (hwnd, minimized) in [(1, false), (2, true)] {
                st.wins.push(goat_platform::wins::Win { hwnd, title: "Files".into(), aumid: String::new(), exe: String::new(), pid: 1, minimized, monitor: 0 });
                st.switch.push(hwnd);
            }
            let ctx = Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 };
            let (w, h) = size(&st, ctx);
            let mut shown = vec![];
            gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
                p.inner(rect(0.0, 0.0, w, h), |p| {
                    let mut ui = Ui::new(p, &st, ctx);
                    draw(&mut ui);
                    shown = ui.out.thumbs.iter().map(|t| t.0).collect();
                })
            })
            .unwrap();
            shown
        });
        assert_eq!(shown, [1, 2]);
    }

    #[test]
    fn protected_windows_are_never_captured_and_thumbs_respect_budget() {
        let (shown, alts) = crate::ui::with_test_gfx(|gfx| {
            let look = goat_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
            let mut st = State::new(Default::default(), look);
            for hwnd in [10, 20, 30] {
                st.wins.push(goat_platform::wins::Win { hwnd, title: format!("Win {hwnd}"), aumid: "App".into(), exe: String::new(), pid: 1, minimized: false, monitor: 1 });
                st.switch.push(hwnd);
            }
            st.protected_windows.insert(20);
            st.window_virtual_desktops.insert(30, false);

            let ctx = Ctx { apps: 0, monitor: 1, w: 1920.0, h: 1080.0 };
            let (w, h) = size(&st, ctx);
            let mut shown = vec![];
            let mut alts = vec![];
            gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
                p.inner(rect(0.0, 0.0, w, h), |p| {
                    let mut ui = Ui::new(p, &st, ctx);
                    draw(&mut ui);
                    shown = ui.out.thumbs.iter().map(|t| t.0).collect();
                    alts = ui.out.spots.iter().filter_map(|s| match s.alt { Act::WindowPalette(h) => Some(h), _ => None }).collect();
                })
            })
            .unwrap();
            (shown, alts)
        });
        assert_eq!(shown, [10, 30]);
        assert!(!shown.contains(&20), "protected window must never be added to DWM thumbs");
        assert_eq!(alts, [10, 20, 30]);
    }

    #[test]
    fn mission_control_groups_by_monitor_and_app_group() {
        let look = goat_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.switcher_mode = SwitcherMode::MissionControl;
        st.monitors = vec![
            goat_platform::util::Monitor { id: 2, name: "M2".into(), x: 0, y: 0, w: 1920, h: 1080, scale: 1.0, primary: true },
            goat_platform::util::Monitor { id: 1, name: "M1".into(), x: -1920, y: 0, w: 1920, h: 1080, scale: 1.0, primary: false },
        ];
        st.wins = vec![
            goat_platform::wins::Win { hwnd: 101, title: "Term 1".into(), aumid: "WT".into(), exe: String::new(), pid: 1, minimized: false, monitor: 1 },
            goat_platform::wins::Win { hwnd: 102, title: "Edge 1".into(), aumid: "Edge".into(), exe: String::new(), pid: 2, minimized: false, monitor: 1 },
            goat_platform::wins::Win { hwnd: 103, title: "Term 2".into(), aumid: "wt".into(), exe: String::new(), pid: 1, minimized: false, monitor: 1 },
            goat_platform::wins::Win { hwnd: 201, title: "Notes".into(), aumid: "".into(), exe: r"C:\Notes.exe".into(), pid: 3, minimized: false, monitor: 2 },
        ];
        st.switch = vec![101, 201, 102, 103];
        let groups = mission_control_groups(&st);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].monitor, 2);
        assert_eq!(groups[0].windows, [201]);
        assert_eq!(groups[1].monitor, 1);
        assert_eq!(groups[1].windows, [101, 103, 102], "same AUMID windows cluster together in MRU group order");
    }

    #[test]
    fn mission_control_navigation_follows_visual_layout_when_mru_differs() {
        let (switch, spots) = crate::ui::with_test_gfx(|gfx| {
            let look = goat_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
            let mut st = State::new(Default::default(), look);
            st.switcher_mode = SwitcherMode::MissionControl;
            st.monitors = vec![
                goat_platform::util::Monitor { id: 2, name: "M2".into(), x: 0, y: 0, w: 1920, h: 1080, scale: 1.0, primary: true },
                goat_platform::util::Monitor { id: 1, name: "M1".into(), x: -1920, y: 0, w: 1920, h: 1080, scale: 1.0, primary: false },
            ];
            // MRU order: [101 (M1,WT), 201 (M2,Notes), 102 (M1,Edge), 103 (M1,WT)]
            // Visual MissionControl order: M2 -> [201], M1 -> [101, 103, 102]
            st.wins = vec![
                goat_platform::wins::Win { hwnd: 101, title: "Term 1".into(), aumid: "WT".into(), exe: String::new(), pid: 1, minimized: false, monitor: 1 },
                goat_platform::wins::Win { hwnd: 201, title: "Notes".into(), aumid: "".into(), exe: r"C:\Notes.exe".into(), pid: 3, minimized: false, monitor: 2 },
                goat_platform::wins::Win { hwnd: 102, title: "Edge 1".into(), aumid: "Edge".into(), exe: String::new(), pid: 2, minimized: false, monitor: 1 },
                goat_platform::wins::Win { hwnd: 103, title: "Term 2".into(), aumid: "wt".into(), exe: String::new(), pid: 1, minimized: false, monitor: 1 },
            ];
            st.switch = vec![101, 201, 102, 103];

            let ctx = Ctx { apps: 0, monitor: 2, w: 1920.0, h: 1080.0 };
            let (w, h) = size(&st, ctx);
            let mut spots: Vec<(isize, Rect)> = vec![];
            gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
                p.inner(rect(0.0, 0.0, w, h), |p| {
                    let mut ui = Ui::new(p, &st, ctx);
                    draw(&mut ui);
                    spots = ui.out.spots.iter().filter_map(|s| match s.act { Act::Window(hwnd) => Some((hwnd, s.r)), _ => None }).collect();
                })
            })
            .unwrap();
            (st.switch, spots)
        });

        let spots_hwnds: Vec<isize> = spots.iter().map(|s| s.0).collect();
        assert_eq!(spots_hwnds, [201, 101, 103, 102]);

        // Start on hwnd 101 (switch idx 0, visual pos 1).
        let mut selected = 0;
        // Right -> visual pos 2 (hwnd 103 -> switch idx 3), NOT switch idx 1 (hwnd 201).
        selected = resolve_switcher_step(&spots_hwnds, &switch, selected, 1);
        assert_eq!(switch[selected], 103);
        // Right -> visual pos 3 (hwnd 102 -> switch idx 2).
        selected = resolve_switcher_step(&spots_hwnds, &switch, selected, 1);
        assert_eq!(switch[selected], 102);
        // Left -> back to hwnd 103 (switch idx 3).
        selected = resolve_switcher_step(&spots_hwnds, &switch, selected, -1);
        assert_eq!(switch[selected], 103);

        // Up from hwnd 103 (row 1, group M1) -> hwnd 201 (row 0, group M2 -> switch idx 1).
        let up = resolve_mission_control_vertical(&spots, &switch, selected, -1.0).unwrap();
        assert_eq!(switch[up], 201);
        // Down from hwnd 201 (row 0, group M2) -> a tile in row 1 (M1), mapped to switch.
        let down = resolve_mission_control_vertical(&spots, &switch, up, 1.0).unwrap();
        assert!(matches!(switch[down], 101 | 103 | 102));
        assert!(spots.iter().find(|(id, _)| *id == switch[down]).unwrap().1.y > spots[0].1.y);
    }

    #[test]
    fn any_number_of_windows_fits_the_screen() {
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (1080.0, 1920.0), (2560.0, 1440.0)] {
            let ctx = Ctx { apps: 0, monitor: 0, w, h };
            for n in 1..60 {
                let (cols, tw, th) = grid(n, ctx);
                assert!(cols as f32 * tw + 2.0 * PAD <= w && n.div_ceil(cols) as f32 * th + 2.0 * PAD <= h * 0.8, "{n} on {w}x{h}");
                assert!(tw > 40.0, "{n} on {w}x{h}: {tw}");
            }
        }
    }

    #[test]
    fn a_short_last_row_stands_in_the_middle() {
        let cells = |n, cols| (0..n).map(|i| cell(i, n, cols)).collect::<Vec<_>>();
        assert_eq!(cells(5, 3), [(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (0.5, 1.0), (1.5, 1.0)]);
        assert_eq!(cells(4, 2), [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)]);
        assert_eq!(cells(1, 1), [(0.0, 0.0)]);
    }

    #[test]
    fn wide_rather_than_tall() {
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let cols = |n| grid(n, ctx).0;
        assert_eq!((cols(1), cols(2), cols(3), cols(4)), (1, 2, 3, 2));
        assert_eq!((cols(5), cols(6), cols(7), cols(8), cols(9)), (3, 3, 4, 4, 3));
    }
}
