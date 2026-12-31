//! Where the islands go: side by side, the whole row in the middle of the screen.

use crate::{rect, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item<K> {
    pub kind: K,
    pub w: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed<K> {
    pub kind: K,
    pub x: f32,
    pub w: f32,
}

/// A row of islands, centred as a whole.
pub fn row<K: Copy>(items: &[Item<K>], width: f32, gap: f32) -> Vec<Placed<K>> {
    let total = items.iter().map(|i| i.w + gap).sum::<f32>() - gap;
    let mut x = ((width - total) / 2.0).round();
    let mut out = Vec::with_capacity(items.len());
    for i in items {
        out.push(Placed { kind: i.kind, x, w: i.w });
        x += i.w + gap;
    }
    out
}

/// One island of a row takes a different width and the others make room for it. `hold` says which
/// point of it stays where it was: 0 is the left edge, 1 the right one. Who no longer fits is left out.
pub fn grow<K: Copy + PartialEq>(row: &[Placed<K>], who: K, w: f32, hold: f32, width: f32, gap: f32, margin: f32) -> Vec<Placed<K>> {
    let Some(at) = row.iter().position(|p| p.kind == who) else { return row.to_vec() };
    let (old, last) = (row[at], (width - margin - w).max(margin));
    let new = Placed { x: (old.x + (old.w - w) * hold).round().clamp(margin, last), w, ..old };
    let mut out = vec![new];
    let mut x = new.x;
    for p in row[..at].iter().rev() {
        x -= gap + p.w;
        if x < margin {
            break;
        }
        out.insert(0, Placed { x, ..*p });
    }
    let mut x = new.x + new.w + gap;
    for p in &row[at + 1..] {
        if x + p.w > width - margin {
            break;
        }
        out.push(Placed { x, ..*p });
        x += p.w + gap;
    }
    out
}

/// How many apps fit. With overflow one slot goes to the "more" button.
pub fn fit_apps(count: usize, slot: f32, pad: f32, room: f32) -> usize {
    let slots = ((room - pad) / slot).floor().max(1.0) as usize;
    if count <= slots {
        count
    } else {
        slots.saturating_sub(1)
    }
}

/// Where a dragged thing belongs, given the centres of all things in order (its own included).
/// A neighbour gives way only once the pointer passes its centre.
pub fn drop_index(centres: &[f32], from: usize, x: f32) -> usize {
    let mut i = from;
    while i + 1 < centres.len() && x > centres[i + 1] {
        i += 1;
    }
    while i > 0 && x < centres[i - 1] {
        i -= 1;
    }
    i
}

pub fn move_item<T>(v: &mut Vec<T>, from: usize, to: usize) {
    if from != to && from < v.len() && to < v.len() {
        let x = v.remove(from);
        v.insert(to, x);
    }
}

/// Where a window of that size goes when it is dropped at a point: around it, but never over the
/// edges of `work`, and no larger than that.
pub fn land(size: (f32, f32), at: (f32, f32), work: Rect) -> Rect {
    let (w, h) = (size.0.min(work.w), size.1.min(work.h));
    let within = |v: f32, a: f32, b: f32| v.clamp(a, b.max(a)).round();
    rect(within(at.0 - w / 2.0, work.x, work.right() - w), within(at.1 - h / 2.0, work.y, work.bottom() - h), w, h)
}

/// Tight bounding box `(x, y, w, h)` covering `boxes`, clamped to `0..w` and `0..h`.
/// Empty input yields `(0, 0, 1, 1)` so an input window stays tiny and never spans the screen.
pub fn input_bounds(boxes: &[(i32, i32, i32, i32, i32)], w: i32, h: i32) -> (i32, i32, i32, i32) {
    let (mw, mh) = (w.max(0), h.max(0));
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for &(l, t, r, b, _) in boxes {
        let (l, t, r, b) = (l.clamp(0, mw), t.clamp(0, mh), r.clamp(0, mw), b.clamp(0, mh));
        if r > l && b > t {
            min_x = min_x.min(l);
            min_y = min_y.min(t);
            max_x = max_x.max(r);
            max_y = max_y.max(b);
        }
    }
    if min_x < max_x && min_y < max_y {
        (min_x, min_y, max_x - min_x, max_y - min_y)
    } else {
        (0, 0, 1, 1)
    }
}

/// Presets for Smart Snap (EXT10-EXT12).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SnapPreset {
    HalfLeft,
    HalfRight,
    ThirdLeft,
    ThirdCenter,
    ThirdRight,
    TwoThirdsLeft,
    TwoThirdsRight,
    QuarterTopLeft,
    QuarterTopRight,
    QuarterBottomLeft,
    QuarterBottomRight,
    UltrawideCenter,
    UltrawideLeft,
    UltrawideRight,
    Center,
}

impl SnapPreset {
    pub const ALL: [SnapPreset; 15] = [
        SnapPreset::HalfLeft,
        SnapPreset::HalfRight,
        SnapPreset::ThirdLeft,
        SnapPreset::ThirdCenter,
        SnapPreset::ThirdRight,
        SnapPreset::TwoThirdsLeft,
        SnapPreset::TwoThirdsRight,
        SnapPreset::QuarterTopLeft,
        SnapPreset::QuarterTopRight,
        SnapPreset::QuarterBottomLeft,
        SnapPreset::QuarterBottomRight,
        SnapPreset::UltrawideLeft,
        SnapPreset::UltrawideCenter,
        SnapPreset::UltrawideRight,
        SnapPreset::Center,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapGridSpec {
    pub preset: SnapPreset,
    pub gap_dip: f32,
    pub dpi_scale: f32,
}

impl SnapGridSpec {
    pub const fn new(preset: SnapPreset, gap_dip: f32, dpi_scale: f32) -> Self {
        Self { preset, gap_dip, dpi_scale }
    }
}

fn finite_rect(r: Rect) -> bool {
    r.x.is_finite() && r.y.is_finite() && r.w.is_finite() && r.h.is_finite()
}

/// Clamps `r` inside `work_area` (`rcWork`), shrinking oversized windows and keeping negative-origin monitors valid.
pub fn clamp_rect_to_work_area(r: Rect, work_area: Rect) -> Rect {
    if !finite_rect(work_area) || work_area.w <= 0.0 || work_area.h <= 0.0 {
        return rect(0.0, 0.0, 0.0, 0.0);
    }
    if !finite_rect(r) {
        return rect(work_area.x, work_area.y, 0.0, 0.0);
    }
    let w = r.w.max(1.0).min(work_area.w).round().min(work_area.w);
    let h = r.h.max(1.0).min(work_area.h).round().min(work_area.h);
    let max_x = (work_area.right() - w).max(work_area.x);
    let max_y = (work_area.bottom() - h).max(work_area.y);
    let x = r.x.round().clamp(work_area.x, max_x);
    let y = r.y.round().clamp(work_area.y, max_y);
    rect(x, y, w, h)
}

/// Computes the target pixel `Rect` for a snap preset within `work_area`, scaling `gap_dip` by `dpi_scale`.
pub fn snap_rect(work_area: Rect, spec: SnapGridSpec) -> Rect {
    if !finite_rect(work_area) || work_area.w <= 0.0 || work_area.h <= 0.0 {
        return rect(0.0, 0.0, 0.0, 0.0);
    }
    let scale = if spec.dpi_scale.is_finite() && spec.dpi_scale > 0.0 { spec.dpi_scale } else { 1.0 };
    let raw_gap = if spec.gap_dip.is_finite() && spec.gap_dip > 0.0 { (spec.gap_dip * scale).round() } else { 0.0 };
    // Keep at least 1px per cell when gap is disproportionately large for a tiny work area.
    let max_gap_x = ((work_area.w - 3.0) / 4.0).floor().max(0.0);
    let max_gap_y = ((work_area.h - 2.0) / 3.0).floor().max(0.0);
    let gap = raw_gap.min(max_gap_x).min(max_gap_y);

    let inner = rect(
        work_area.x + gap,
        work_area.y + gap,
        (work_area.w - 2.0 * gap).max(1.0),
        (work_area.h - 2.0 * gap).max(1.0),
    );
    let half_w = ((inner.w - gap) / 2.0).floor().max(1.0);
    let half_h = ((inner.h - gap) / 2.0).floor().max(1.0);
    let third_w = ((inner.w - 2.0 * gap) / 3.0).floor().max(1.0);
    let uw_side_w = ((inner.w - 2.0 * gap) * 0.25).floor().max(1.0);

    let out = match spec.preset {
        SnapPreset::HalfLeft => rect(inner.x, inner.y, half_w, inner.h),
        SnapPreset::HalfRight => {
            let x = inner.x + half_w + gap;
            rect(x, inner.y, (inner.right() - x).max(1.0), inner.h)
        }
        SnapPreset::ThirdLeft => rect(inner.x, inner.y, third_w, inner.h),
        SnapPreset::ThirdCenter => rect(inner.x + third_w + gap, inner.y, third_w, inner.h),
        SnapPreset::ThirdRight => {
            let x = inner.x + 2.0 * (third_w + gap);
            rect(x, inner.y, (inner.right() - x).max(1.0), inner.h)
        }
        SnapPreset::TwoThirdsLeft => rect(inner.x, inner.y, (2.0 * third_w + gap).min(inner.w), inner.h),
        SnapPreset::TwoThirdsRight => {
            let x = inner.x + third_w + gap;
            rect(x, inner.y, (inner.right() - x).max(1.0), inner.h)
        }
        SnapPreset::QuarterTopLeft => rect(inner.x, inner.y, half_w, half_h),
        SnapPreset::QuarterTopRight => {
            let x = inner.x + half_w + gap;
            rect(x, inner.y, (inner.right() - x).max(1.0), half_h)
        }
        SnapPreset::QuarterBottomLeft => {
            let y = inner.y + half_h + gap;
            rect(inner.x, y, half_w, (inner.bottom() - y).max(1.0))
        }
        SnapPreset::QuarterBottomRight => {
            let x = inner.x + half_w + gap;
            let y = inner.y + half_h + gap;
            rect(x, y, (inner.right() - x).max(1.0), (inner.bottom() - y).max(1.0))
        }
        SnapPreset::UltrawideLeft => rect(inner.x, inner.y, uw_side_w, inner.h),
        SnapPreset::UltrawideCenter => {
            let x = inner.x + uw_side_w + gap;
            let w = (inner.right() - uw_side_w - gap - x).max(1.0);
            rect(x, inner.y, w, inner.h)
        }
        SnapPreset::UltrawideRight => {
            let x = (inner.right() - uw_side_w).max(inner.x);
            rect(x, inner.y, (inner.right() - x).max(1.0), inner.h)
        }
        SnapPreset::Center => {
            let w = (inner.w * 0.7).round().clamp(1.0, inner.w);
            let h = (inner.h * 0.8).round().clamp(1.0, inner.h);
            let x = (inner.x + (inner.w - w) / 2.0).round();
            let y = (inner.y + (inner.h - h) / 2.0).round();
            rect(x, y, w, h)
        }
    };
    clamp_rect_to_work_area(out, work_area)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapUndoEntry {
    pub hwnd: isize,
    pub pid: u32,
    pub create_time: u64,
    pub pre_rect: Rect,
    pub applied_rect: Rect,
    pub generation: u64,
}

/// Bounded reversible snap history that refuses undo if the window was manually moved/resized after snapping.
#[derive(Clone, Debug)]
pub struct SnapUndoStack {
    entries: Vec<SnapUndoEntry>,
    capacity: usize,
    next_generation: u64,
}

impl Default for SnapUndoStack {
    fn default() -> Self {
        Self::new(64)
    }
}

fn rects_close(a: Rect, b: Rect) -> bool {
    (a.x - b.x).abs() < 0.5 && (a.y - b.y).abs() < 0.5 && (a.w - b.w).abs() < 0.5 && (a.h - b.h).abs() < 0.5
}

impl SnapUndoStack {
    pub fn new(capacity: usize) -> Self {
        Self { entries: Vec::new(), capacity, next_generation: 0 }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn remove_window(&mut self, hwnd: isize) {
        self.entries.retain(|e| e.hwnd != hwnd);
    }

    pub fn peek(&self, hwnd: isize) -> Option<&SnapUndoEntry> {
        self.entries.iter().rev().find(|e| e.hwnd == hwnd)
    }

    pub fn push(&mut self, hwnd: isize, pid: u32, create_time: u64, pre_rect: Rect, applied_rect: Rect) -> u64 {
        self.next_generation += 1;
        let generation = self.next_generation;
        if self.capacity == 0 {
            return generation;
        }
        // Purge stale entries from a reused HWND belonging to a different process instance.
        self.entries.retain(|e| !(e.hwnd == hwnd && (e.pid != pid || e.create_time != create_time)));
        if self.entries.len() >= self.capacity {
            let overflow = self.entries.len() + 1 - self.capacity;
            self.entries.drain(..overflow);
        }
        self.entries.push(SnapUndoEntry { hwnd, pid, create_time, pre_rect, applied_rect, generation });
        generation
    }

    /// Pops and returns `pre_rect` only if the latest snap for `hwnd` still matches `current_rect`.
    /// If the user moved or resized the window manually, refuses undo (`None`) and clears invalidated entries for `hwnd`.
    pub fn pop_undo_if_unmodified(&mut self, hwnd: isize, current_rect: Rect) -> Option<Rect> {
        let idx = self.entries.iter().rposition(|e| e.hwnd == hwnd)?;
        if rects_close(self.entries[idx].applied_rect, current_rect) {
            Some(self.entries.remove(idx).pre_rect)
        } else {
            self.entries.retain(|e| e.hwnd != hwnd);
            None
        }
    }

    /// Identity-verified variant checking `(pid, create_time)` to protect against HWND reuse.
    pub fn pop_undo_if_unmodified_for(&mut self, hwnd: isize, pid: u32, create_time: u64, current_rect: Rect) -> Option<Rect> {
        let idx = self.entries.iter().rposition(|e| e.hwnd == hwnd)?;
        let entry = self.entries[idx];
        if entry.pid != pid || entry.create_time != create_time {
            self.entries.retain(|e| e.hwnd != hwnd);
            return None;
        }
        if rects_close(entry.applied_rect, current_rect) {
            Some(self.entries.remove(idx).pre_rect)
        } else {
            self.entries.retain(|e| e.hwnd != hwnd);
            None
        }
    }
}

/// Screen corners for Smart Corners (EXT13-EXT15).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CornerAction {
    #[default]
    Off,
    ShowDesktop,
    Launcher,
    Controls,
    MissionControl,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CornerBinding {
    pub click: CornerAction,
    pub hover: CornerAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CornerPolicy {
    pub top_left: CornerBinding,
    pub top_right: CornerBinding,
    pub bottom_left: CornerBinding,
    pub bottom_right: CornerBinding,
    pub hover_enabled: bool,
    pub dwell_ms: u64,
    pub cooldown_ms: u64,
    pub hit_size_dip: u32,
}

impl Default for CornerPolicy {
    fn default() -> Self {
        Self {
            top_left: CornerBinding { click: CornerAction::Off, hover: CornerAction::Off },
            top_right: CornerBinding { click: CornerAction::Off, hover: CornerAction::Off },
            bottom_left: CornerBinding { click: CornerAction::Off, hover: CornerAction::Off },
            bottom_right: CornerBinding { click: CornerAction::ShowDesktop, hover: CornerAction::Off },
            hover_enabled: false,
            dwell_ms: 450,
            cooldown_ms: 800,
            hit_size_dip: 8,
        }
    }
}

impl CornerPolicy {
    pub fn binding(&self, corner: Corner) -> CornerBinding {
        match corner {
            Corner::TopLeft => self.top_left,
            Corner::TopRight => self.top_right,
            Corner::BottomLeft => self.bottom_left,
            Corner::BottomRight => self.bottom_right,
        }
    }

    pub fn set_binding(&mut self, corner: Corner, binding: CornerBinding) {
        match corner {
            Corner::TopLeft => self.top_left = binding,
            Corner::TopRight => self.top_right = binding,
            Corner::BottomLeft => self.bottom_left = binding,
            Corner::BottomRight => self.bottom_right = binding,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CornerSuppression {
    pub fullscreen: bool,
    pub cursor_confined: bool,
    pub rdp_locked: bool,
    pub secure_desktop: bool,
}

impl CornerSuppression {
    pub const fn any(&self) -> bool {
        self.fullscreen || self.cursor_confined || self.rdp_locked || self.secure_desktop
    }
}

/// Returns which corner of `monitor_rect` contains `point`, using `hit_px` square corner targets.
pub fn hit_corner(monitor_rect: Rect, point: (f32, f32), hit_px: f32) -> Option<Corner> {
    if !hit_px.is_finite()
        || hit_px <= 0.0
        || !finite_rect(monitor_rect)
        || monitor_rect.w <= 0.0
        || monitor_rect.h <= 0.0
        || !point.0.is_finite()
        || !point.1.is_finite()
        || !monitor_rect.contains(point.0, point.1)
    {
        return None;
    }
    let hx = hit_px.min(monitor_rect.w / 2.0);
    let hy = hit_px.min(monitor_rect.h / 2.0);
    let left = point.0 < monitor_rect.x + hx;
    let right = point.0 >= monitor_rect.right() - hx;
    let top = point.1 < monitor_rect.y + hy;
    let bottom = point.1 >= monitor_rect.bottom() - hy;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(Corner::TopLeft),
        (_, true, true, _) => Some(Corner::TopRight),
        (true, _, _, true) => Some(Corner::BottomLeft),
        (_, true, _, true) => Some(Corner::BottomRight),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CornerTracker {
    active_corner: Option<(isize, Corner)>,
    entered_at_ms: u64,
    last_fired_ms: Option<u64>,
    fired_while_dwelling: bool,
}

impl CornerTracker {
    pub fn reset(&mut self) {
        self.active_corner = None;
        self.entered_at_ms = 0;
        self.fired_while_dwelling = false;
    }

    pub fn evaluate(
        &mut self,
        policy: &CornerPolicy,
        suppression: CornerSuppression,
        monitor: isize,
        corner: Option<Corner>,
        clicked: bool,
        now_ms: u64,
    ) -> Option<CornerAction> {
        if suppression.any() {
            self.reset();
            return None;
        }
        let Some(corner) = corner else {
            self.reset();
            return None;
        };
        let binding = policy.binding(corner);
        if clicked {
            self.active_corner = Some((monitor, corner));
            self.entered_at_ms = now_ms;
            self.fired_while_dwelling = true;
            if binding.click == CornerAction::Off {
                return None;
            }
            self.last_fired_ms = Some(now_ms);
            return Some(binding.click);
        }
        if !policy.hover_enabled || binding.hover == CornerAction::Off {
            self.active_corner = Some((monitor, corner));
            return None;
        }
        let in_cooldown = self.last_fired_ms.is_some_and(|t| now_ms.saturating_sub(t) < policy.cooldown_ms);
        if self.active_corner != Some((monitor, corner)) {
            self.active_corner = Some((monitor, corner));
            self.entered_at_ms = now_ms;
            self.fired_while_dwelling = false;
            if policy.dwell_ms == 0 && !in_cooldown {
                self.fired_while_dwelling = true;
                self.last_fired_ms = Some(now_ms);
                return Some(binding.hover);
            }
            return None;
        }
        if self.fired_while_dwelling || in_cooldown {
            return None;
        }
        if now_ms.saturating_sub(self.entered_at_ms) >= policy.dwell_ms {
            self.fired_while_dwelling = true;
            self.last_fired_ms = Some(now_ms);
            return Some(binding.hover);
        }
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShowDesktopEntry {
    pub hwnd: isize,
    pub pid: u32,
    pub create_time: u64,
}

/// Reversible Peek/Show Desktop journal: records exact windows minimized by GOAT in a generation
/// and restores only those that remain minimized and alive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShowDesktopJournal {
    pub generation: u64,
    active: Option<(u64, Vec<ShowDesktopEntry>)>,
}

impl ShowDesktopJournal {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn active_generation(&self) -> Option<u64> {
        self.active.as_ref().map(|(g, _)| *g)
    }

    pub fn record_minimized(&mut self, entries: Vec<ShowDesktopEntry>) -> u64 {
        self.generation += 1;
        if entries.is_empty() {
            self.active = None;
        } else {
            self.active = Some((self.generation, entries));
        }
        self.generation
    }

    pub fn take_restore_targets(
        &mut self,
        generation: u64,
        mut still_minimized: impl FnMut(&ShowDesktopEntry) -> bool,
    ) -> Vec<ShowDesktopEntry> {
        let Some((active_gen, entries)) = self.active.take() else {
            return Vec::new();
        };
        if active_gen != generation {
            self.active = Some((active_gen, entries));
            return Vec::new();
        }
        entries.into_iter().filter(|e| still_minimized(e)).collect()
    }

    pub fn clear(&mut self) {
        self.active = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_dropped_window_stays_on_its_screen() {
        let work = rect(-1920.0, 360.0, 1920.0, 1040.0);
        assert_eq!(land((800.0, 600.0), (-960.0, 880.0), work), rect(-1360.0, 580.0, 800.0, 600.0));
        assert_eq!(land((800.0, 600.0), (-1919.0, 361.0), work), rect(-1920.0, 360.0, 800.0, 600.0));
        assert_eq!(land((800.0, 600.0), (-1.0, 1399.0), work), rect(-800.0, 800.0, 800.0, 600.0));
        assert_eq!(land((2560.0, 1400.0), (-5.0, 900.0), work), work);
    }
    fn it(k: char, w: f32) -> Item<char> {
        Item { kind: k, w }
    }
    fn even(p: &[Placed<char>]) -> bool {
        p.windows(2).all(|w| (w[1].x - w[0].x - w[0].w - 8.0).abs() < 1e-3)
    }
    #[test]
    fn the_row_is_centred_whatever_is_in_it() {
        for items in [vec![it('p', 230.0)], vec![it('s', 232.0), it('p', 230.0), it('a', 346.0), it('i', 96.0)], vec![it('p', 200.0), it('a', 300.0)]] {
            let p = row(&items, 1920.0, 8.0);
            let last = p.last().unwrap();
            assert!(even(&p) && p.len() == items.len(), "{p:?}");
            assert!((p[0].x - (1920.0 - last.x - last.w)).abs() <= 1.0, "{p:?}");
        }
    }
    #[test]
    fn neighbours_step_back_from_the_one_that_grows() {
        let r = row(&[it('s', 200.0), it('p', 200.0), it('a', 300.0)], 1200.0, 8.0);
        let p = grow(&r, 'p', 400.0, 0.5, 1200.0, 8.0, 8.0);
        assert!(even(&p) && p.len() == 3);
        assert_eq!(p[1].x + 200.0, r[1].x + 100.0, "it stays over the same place");
        // The one at the end grows outwards and nobody has to move.
        let p = grow(&r, 's', 300.0, 1.0, 1200.0, 8.0, 8.0);
        assert_eq!((p[0].x + p[0].w, p[1], p[2]), (r[0].x + r[0].w, r[1], r[2]));
    }
    #[test]
    fn what_grows_stays_on_the_screen() {
        let r = row(&[it('w', 100.0), it('s', 200.0), it('p', 200.0), it('a', 300.0)], 1000.0, 8.0);
        let p = grow(&r, 's', 400.0, 1.0, 1000.0, 8.0, 8.0);
        assert_eq!(p[0], Placed { kind: 's', x: 8.0, w: 400.0 });
        assert!(even(&p) && p.last().unwrap().x + p.last().unwrap().w <= 992.0);
        assert_eq!(p.iter().map(|p| p.kind).collect::<String>(), "spa", "the outermost gives way");
    }
    #[test]
    fn overflow_keeps_room_for_more() {
        assert_eq!(fit_apps(5, 40.0, 10.0, 210.0), 5);
        assert_eq!(fit_apps(6, 40.0, 10.0, 210.0), 4);
        assert_eq!(fit_apps(3, 40.0, 10.0, 0.0), 0);
    }
    #[test]
    fn neighbours_wait_for_the_pointer() {
        let c = [20.0, 60.0, 100.0, 140.0];
        assert_eq!(drop_index(&c, 1, 95.0), 1);
        assert_eq!(drop_index(&c, 1, 101.0), 2);
        assert_eq!(drop_index(&c, 1, 500.0), 3);
        assert_eq!(drop_index(&c, 3, 19.0), 0);
        let mut v = vec![1, 2, 3, 4];
        move_item(&mut v, 0, 2);
        assert_eq!(v, [2, 3, 1, 4]);
    }
    #[test]
    fn input_bounds_tightly_wraps_active_regions() {
        assert_eq!(input_bounds(&[], 1920, 1080), (0, 0, 1, 1));
        assert_eq!(input_bounds(&[(500, 500, 500, 520, 0), (-50, -50, -10, -10, 0)], 1920, 1080), (0, 0, 1, 1));
        let bar_and_panel = [(400, 1020, 1520, 1080, 20), (760, 420, 1160, 1020, 24)];
        let b = input_bounds(&bar_and_panel, 1920, 1080);
        assert_eq!(b, (400, 420, 1120, 660));
        assert!(b.2 < 1920 && b.3 < 1080);
        assert_eq!(input_bounds(&[(-40, 1030, 2000, 1120, 18)], 1920, 1080), (0, 1030, 1920, 50));
    }

    fn contained_in(inner: Rect, outer: Rect) -> bool {
        inner.x >= outer.x
            && inner.y >= outer.y
            && inner.right() <= outer.right()
            && inner.bottom() <= outer.bottom()
            && inner.w > 0.0
            && inner.h > 0.0
    }

    #[test]
    fn snap_presets_tile_cleanly_across_negative_coords_and_mixed_dpi() {
        let monitors = [
            (rect(0.0, 0.0, 1920.0, 1040.0), 1.0),
            (rect(-2560.0, 120.0, 2560.0, 1400.0), 1.25),
            (rect(1920.0, -300.0, 3440.0, 1400.0), 1.5),
            (rect(0.0, 0.0, 3840.0, 2100.0), 2.0),
        ];
        for (work, scale) in monitors {
            let gap = 8.0_f32;
            let px_gap = (gap * scale).round();
            for preset in SnapPreset::ALL {
                let r = snap_rect(work, SnapGridSpec::new(preset, gap, scale));
                assert!(contained_in(r, work), "{preset:?} @ {scale}x on {work:?} -> {r:?}");
            }

            let hl = snap_rect(work, SnapGridSpec::new(SnapPreset::HalfLeft, gap, scale));
            let hr = snap_rect(work, SnapGridSpec::new(SnapPreset::HalfRight, gap, scale));
            assert_eq!(hl.x, work.x + px_gap);
            assert_eq!(hl.right() + px_gap, hr.x);
            assert_eq!(hr.right() + px_gap, work.right());

            let t1 = snap_rect(work, SnapGridSpec::new(SnapPreset::ThirdLeft, gap, scale));
            let t2 = snap_rect(work, SnapGridSpec::new(SnapPreset::ThirdCenter, gap, scale));
            let t3 = snap_rect(work, SnapGridSpec::new(SnapPreset::ThirdRight, gap, scale));
            let two_l = snap_rect(work, SnapGridSpec::new(SnapPreset::TwoThirdsLeft, gap, scale));
            let two_r = snap_rect(work, SnapGridSpec::new(SnapPreset::TwoThirdsRight, gap, scale));
            assert_eq!(t1.right() + px_gap, t2.x);
            assert_eq!(t2.right() + px_gap, t3.x);
            assert_eq!(t1.right() + px_gap, two_r.x);
            assert_eq!(two_l.right() + px_gap, t3.x);

            let qtl = snap_rect(work, SnapGridSpec::new(SnapPreset::QuarterTopLeft, gap, scale));
            let qtr = snap_rect(work, SnapGridSpec::new(SnapPreset::QuarterTopRight, gap, scale));
            let qbl = snap_rect(work, SnapGridSpec::new(SnapPreset::QuarterBottomLeft, gap, scale));
            let qbr = snap_rect(work, SnapGridSpec::new(SnapPreset::QuarterBottomRight, gap, scale));
            assert_eq!(qtl.right() + px_gap, qtr.x);
            assert_eq!(qtl.bottom() + px_gap, qbl.y);
            assert_eq!(qbl.right() + px_gap, qbr.x);
            assert_eq!(qtr.bottom() + px_gap, qbr.y);

            let uwl = snap_rect(work, SnapGridSpec::new(SnapPreset::UltrawideLeft, gap, scale));
            let uwc = snap_rect(work, SnapGridSpec::new(SnapPreset::UltrawideCenter, gap, scale));
            let uwr = snap_rect(work, SnapGridSpec::new(SnapPreset::UltrawideRight, gap, scale));
            assert_eq!(uwl.right() + px_gap, uwc.x);
            assert_eq!(uwc.right() + px_gap, uwr.x);
            assert!(uwc.w > uwl.w && uwc.w > uwr.w);

            let ctr = snap_rect(work, SnapGridSpec::new(SnapPreset::Center, gap, scale));
            assert!((ctr.cx() - work.cx()).abs() <= 1.0);
            assert!((ctr.cy() - work.cy()).abs() <= 1.0);
        }
    }

    #[test]
    fn clamp_rect_handles_topology_changes_and_negative_monitors() {
        let new_work = rect(-1920.0, 0.0, 1920.0, 1040.0);
        assert_eq!(clamp_rect_to_work_area(rect(-2500.0, -100.0, 800.0, 600.0), new_work), rect(-1920.0, 0.0, 800.0, 600.0));
        assert_eq!(clamp_rect_to_work_area(rect(500.0, 500.0, 3000.0, 2000.0), new_work), new_work);
        assert_eq!(clamp_rect_to_work_area(rect(0.0, 0.0, 100.0, 100.0), rect(0.0, 0.0, 0.0, 0.0)), rect(0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn snap_undo_stack_restores_unmodified_and_rejects_manual_move_or_resize() {
        let mut stack = SnapUndoStack::new(3);
        let pre1 = rect(100.0, 100.0, 800.0, 600.0);
        let snap1 = rect(0.0, 0.0, 960.0, 1040.0);
        let snap2 = rect(960.0, 0.0, 960.0, 1040.0);
        let g1 = stack.push(10, 100, 5000, pre1, snap1);
        let g2 = stack.push(10, 100, 5000, snap1, snap2);
        assert_eq!((g1, g2), (1, 2));

        // Unmodified second snap undoes back to snap1, then snap1 undoes back to pre1.
        assert_eq!(stack.pop_undo_if_unmodified(10, snap2), Some(snap1));
        assert_eq!(stack.pop_undo_if_unmodified(10, snap1), Some(pre1));
        assert!(stack.is_empty());

        // Manual move or resize after snap refuses undo.
        stack.push(20, 200, 6000, pre1, snap1);
        assert_eq!(stack.pop_undo_if_unmodified(20, rect(12.0, 0.0, 960.0, 1040.0)), None);
        assert_eq!(stack.pop_undo_if_unmodified(20, snap1), None, "invalidated by manual move");

        stack.push(21, 201, 6001, pre1, snap1);
        assert_eq!(stack.pop_undo_if_unmodified(21, rect(0.0, 0.0, 900.0, 1040.0)), None);

        // HWND reuse with different pid/create_time is rejected.
        stack.push(30, 300, 7000, pre1, snap1);
        assert_eq!(stack.pop_undo_if_unmodified_for(30, 300, 7001, snap1), None);

        // Bounded capacity drops oldest entries.
        let mut bounded = SnapUndoStack::new(2);
        bounded.push(1, 1, 1, pre1, snap1);
        bounded.push(2, 2, 2, pre1, snap1);
        bounded.push(3, 3, 3, pre1, snap1);
        assert_eq!(bounded.len(), 2);
        assert_eq!(bounded.pop_undo_if_unmodified(1, snap1), None);
        assert_eq!(bounded.pop_undo_if_unmodified(2, snap1), Some(pre1));
        assert_eq!(bounded.pop_undo_if_unmodified(3, snap1), Some(pre1));
    }

    #[test]
    fn corner_tracker_respects_defaults_dwell_cooldown_and_suppressions() {
        let mut policy = CornerPolicy::default();
        assert_eq!(policy.bottom_right.click, CornerAction::ShowDesktop);
        assert_eq!(policy.top_left.click, CornerAction::Off);
        assert!(!policy.hover_enabled);

        let mon = rect(-1920.0, 0.0, 1920.0, 1080.0);
        assert_eq!(hit_corner(mon, (-1920.0, 0.0), 8.0), Some(Corner::TopLeft));
        assert_eq!(hit_corner(mon, (-1.0, 1079.0), 8.0), Some(Corner::BottomRight));
        assert_eq!(hit_corner(mon, (-960.0, 540.0), 8.0), None);

        let mut tracker = CornerTracker::default();
        let none = CornerSuppression::default();

        // Default: bottom-right click fires ShowDesktop; hover does not fire when hover_enabled == false.
        assert_eq!(tracker.evaluate(&policy, none, 1, Some(Corner::BottomRight), false, 100), None);
        assert_eq!(tracker.evaluate(&policy, none, 1, Some(Corner::BottomRight), false, 2000), None);
        assert_eq!(tracker.evaluate(&policy, none, 1, Some(Corner::BottomRight), true, 2100), Some(CornerAction::ShowDesktop));

        // Enable hover-dwell on TopLeft with 300ms dwell, 500ms cooldown.
        policy.hover_enabled = true;
        policy.dwell_ms = 300;
        policy.cooldown_ms = 500;
        policy.top_left.hover = CornerAction::MissionControl;

        assert_eq!(tracker.evaluate(&policy, none, 1, Some(Corner::TopLeft), false, 3000), None);
        assert_eq!(tracker.evaluate(&policy, none, 1, Some(Corner::TopLeft), false, 3299), None);
        assert_eq!(tracker.evaluate(&policy, none, 1, Some(Corner::TopLeft), false, 3300), Some(CornerAction::MissionControl));
        // Staying in corner must not re-fire.
        assert_eq!(tracker.evaluate(&policy, none, 1, Some(Corner::TopLeft), false, 5000), None);

        // Leaving and re-entering within cooldown must not fire immediately after dwell.
        assert_eq!(tracker.evaluate(&policy, none, 1, None, false, 3400), None);
        assert_eq!(tracker.evaluate(&policy, none, 1, Some(Corner::TopLeft), false, 3450), None);
        assert_eq!(tracker.evaluate(&policy, none, 1, Some(Corner::TopLeft), false, 3750), None, "still inside 500ms cooldown from 3300");

        // After cooldown expires, re-entry + dwell succeeds.
        assert_eq!(tracker.evaluate(&policy, none, 1, None, false, 3850), None);
        assert_eq!(tracker.evaluate(&policy, none, 1, Some(Corner::TopLeft), false, 3900), None);
        assert_eq!(tracker.evaluate(&policy, none, 1, Some(Corner::TopLeft), false, 4200), Some(CornerAction::MissionControl));

        // Suppression blocks both hover and click.
        for supp in [
            CornerSuppression { fullscreen: true, ..none },
            CornerSuppression { cursor_confined: true, ..none },
            CornerSuppression { rdp_locked: true, ..none },
            CornerSuppression { secure_desktop: true, ..none },
        ] {
            assert_eq!(tracker.evaluate(&policy, supp, 1, Some(Corner::BottomRight), true, 5000), None);
            assert_eq!(tracker.evaluate(&policy, supp, 1, Some(Corner::TopLeft), false, 5500), None);
        }
    }

    #[test]
    fn show_desktop_journal_restores_only_still_minimized_alive_windows_of_generation() {
        let mut journal = ShowDesktopJournal::new();
        let w1 = ShowDesktopEntry { hwnd: 101, pid: 10, create_time: 1000 };
        let w2 = ShowDesktopEntry { hwnd: 102, pid: 20, create_time: 2000 };
        let w3 = ShowDesktopEntry { hwnd: 103, pid: 30, create_time: 3000 };

        let gen1 = journal.record_minimized(vec![w1, w2, w3]);
        assert_eq!(gen1, 1);
        assert!(journal.is_active());

        // Stale or wrong generation must not consume the active journal.
        assert!(journal.take_restore_targets(gen1 + 1, |_| true).is_empty());
        assert!(journal.is_active());

        // Suppose w2 was manually restored by the user and w3 was closed; only w1 remains minimized & alive.
        let targets = journal.take_restore_targets(gen1, |e| e.hwnd == 101);
        assert_eq!(targets, vec![w1]);
        assert!(!journal.is_active());
        assert!(journal.take_restore_targets(gen1, |_| true).is_empty());
    }

    #[test]
    fn non_finite_inputs_to_clamp_snap_and_hit_corner_never_panic() {
        let valid_work = rect(100.0, 50.0, 1920.0, 1040.0);
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(
                clamp_rect_to_work_area(rect(bad, 10.0, 800.0, 600.0), valid_work),
                rect(valid_work.x, valid_work.y, 0.0, 0.0)
            );
            assert_eq!(
                clamp_rect_to_work_area(rect(10.0, bad, 800.0, 600.0), valid_work),
                rect(valid_work.x, valid_work.y, 0.0, 0.0)
            );
            assert_eq!(
                clamp_rect_to_work_area(rect(10.0, 10.0, bad, 600.0), valid_work),
                rect(valid_work.x, valid_work.y, 0.0, 0.0)
            );
            assert_eq!(
                clamp_rect_to_work_area(rect(10.0, 10.0, 800.0, bad), valid_work),
                rect(valid_work.x, valid_work.y, 0.0, 0.0)
            );

            assert_eq!(
                clamp_rect_to_work_area(rect(10.0, 10.0, 800.0, 600.0), rect(bad, 0.0, 1920.0, 1080.0)),
                rect(0.0, 0.0, 0.0, 0.0)
            );
            assert_eq!(
                clamp_rect_to_work_area(rect(10.0, 10.0, 800.0, 600.0), rect(0.0, 0.0, bad, 1080.0)),
                rect(0.0, 0.0, 0.0, 0.0)
            );
            assert_eq!(
                clamp_rect_to_work_area(rect(bad, bad, bad, bad), rect(bad, bad, bad, bad)),
                rect(0.0, 0.0, 0.0, 0.0)
            );

            assert_eq!(
                snap_rect(rect(bad, 0.0, 1920.0, 1080.0), SnapGridSpec::new(SnapPreset::HalfLeft, 8.0, 1.0)),
                rect(0.0, 0.0, 0.0, 0.0)
            );
            assert_eq!(
                snap_rect(rect(0.0, 0.0, 1920.0, bad), SnapGridSpec::new(SnapPreset::Center, 8.0, 1.0)),
                rect(0.0, 0.0, 0.0, 0.0)
            );
            let snapped = snap_rect(valid_work, SnapGridSpec::new(SnapPreset::HalfLeft, bad, bad));
            assert!(contained_in(snapped, valid_work));

            assert_eq!(hit_corner(valid_work, (bad, 50.0), 8.0), None);
            assert_eq!(hit_corner(valid_work, (100.0, bad), 8.0), None);
            assert_eq!(hit_corner(valid_work, (100.0, 50.0), bad), None);
            assert_eq!(hit_corner(rect(bad, 0.0, 1920.0, 1080.0), (100.0, 50.0), 8.0), None);
            assert_eq!(hit_corner(rect(0.0, 0.0, bad, 1080.0), (0.0, 0.0), 8.0), None);
        }
    }
}
