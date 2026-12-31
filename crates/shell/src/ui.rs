//! The controls. A view is a function that draws itself and says what can be clicked;
//! anything that has to move is declared here and carried out by the compositor.
use crate::state::*;
use goat_compose::{Align, Bitmap, Painter, TextStyle};
use goat_core::color::{Color, Palette};
use goat_core::looks::DesignTokens;
use goat_core::support::CapabilityStatus;
use goat_core::{rect, Rect};
use std::rc::Rc;

pub mod g {
    //! Glyphs of Segoe Fluent Icons.
    pub const SETTINGS: char = '\u{E713}';
    pub const SEARCH: char = '\u{E721}';
    pub const REFRESH: char = '\u{E72C}';
    pub const WIFI: [char; 5] = ['\u{EB5E}', '\u{E872}', '\u{E873}', '\u{E874}', '\u{E701}'];
    pub const ETHERNET: char = '\u{E839}';
    pub const OFFLINE: char = '\u{F384}';
    pub const BLUETOOTH: char = '\u{E702}';
    pub const VOLUME: [char; 4] = ['\u{E992}', '\u{E993}', '\u{E994}', '\u{E995}'];
    pub const MUTE: char = '\u{E74F}';
    pub const POWER: char = '\u{E7E8}';
    pub const LOCK: char = '\u{E72E}';
    pub const MOON: char = '\u{E708}';
    pub const RESTART: char = '\u{E777}';
    pub const SIGN_OUT: char = '\u{F3B1}';
    pub const PLAY: char = '\u{F5B0}';
    pub const PAUSE: char = '\u{F8AE}';
    pub const NEXT: char = '\u{F8AD}';
    pub const PREV: char = '\u{F8AC}';
    pub const BELL: char = '\u{EA8F}';
    pub const CALENDAR: char = '\u{E787}';
    pub const ADD: char = '\u{E710}';
    pub const DOWNLOAD: char = '\u{E896}';
    pub const DELETE: char = '\u{E74D}';
    pub const PIN: char = '\u{E718}';
    pub const UNPIN: char = '\u{E77A}';
    pub const CLOSE: char = '\u{E711}';
    pub const CHECK: char = '\u{E73E}';
    pub const RIGHT: char = '\u{E76C}';
    pub const LEFT: char = '\u{E76B}';
    pub const DOWN: char = '\u{E70D}';
    pub const UP: char = '\u{E70E}';
    pub const BACK: char = '\u{E72B}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const FILE: char = '\u{E8A5}';
    pub const GLOBE: char = '\u{E774}';
    pub const CALC: char = '\u{E8EF}';
    pub const COPY: char = '\u{E8C8}';
    pub const PASTE: char = '\u{E77F}';
    pub const CAMERA: char = '\u{E722}';
    pub const MIC: char = '\u{E720}';
    pub const SUN: char = '\u{E706}';
    pub const NIGHT: char = '\u{F08C}';
    pub const TIMER: char = '\u{E916}';
    pub const CLOCK: char = '\u{E823}';
    pub const CPU: char = '\u{E950}';
    pub const MEMORY: char = '\u{EEA0}';
    pub const DISK: char = '\u{EDA2}';
    pub const NETWORK: char = '\u{E968}';
    pub const HEADPHONES: char = '\u{E7F6}';
    pub const SPEAKER: char = '\u{E7F5}';
    pub const KEYBOARD: char = '\u{E765}';
    pub const PERSON: char = '\u{E77B}';
    pub const BRUSH: char = '\u{E771}';
    pub const APPS: char = '\u{E71D}';
    pub const INFO: char = '\u{E946}';
    pub const LINK: char = '\u{E71B}';
    pub const SHIELD: char = '\u{EA18}';
    pub const PICTURE: char = '\u{E8B9}';
    pub const TEXT: char = '\u{E8D2}';
    pub const MORE: char = '\u{E712}';
    pub const LEAF: char = '\u{EC0A}';
    pub const SPEED: char = '\u{EC4A}';
    pub const CODE: char = '\u{E943}';
    pub const HOME: char = '\u{E80F}';
    pub const HIDE: char = '\u{ED1A}';
    pub const WINDOW: char = '\u{E8A7}';
    pub const FOCUS: char = '\u{F272}';
    pub const TODO: char = '\u{E9D5}';
    pub const STASH: char = '\u{F0E3}';
    pub const BOLT: char = '\u{E945}';
    pub const SCREEN: char = '\u{E7F4}';
    pub const PLACE: char = '\u{E707}';
    pub const CAST: char = '\u{EC15}';
    pub const PICKER: char = '\u{EF3C}';
    pub const ACCESS: char = '\u{E776}';
    pub const EDIT: char = '\u{E70F}';
    pub const KEY: char = '\u{E8D7}';
    pub const STOP: char = '\u{E71A}';
    pub const BATTERY: [char; 11] = ['\u{E850}', '\u{E851}', '\u{E852}', '\u{E853}', '\u{E854}', '\u{E855}', '\u{E856}', '\u{E857}', '\u{E858}', '\u{E859}', '\u{E83F}'];
    pub const CHARGING: [char; 11] = ['\u{E85A}', '\u{E85B}', '\u{E85C}', '\u{E85D}', '\u{E85E}', '\u{E85F}', '\u{E860}', '\u{E861}', '\u{E862}', '\u{E83E}', '\u{EA93}'];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Button,
    Toggle(bool),
    Radio(bool),
    Slider,
    Field,
    Badge,
    Diagnostic,
}

#[derive(Clone)]
pub struct Spot {
    pub r: Rect,
    pub act: Act,
    /// Right click.
    pub alt: Act,
    /// For screen readers.
    pub label: String,
    /// What it shows at the moment, also for them; may change while the button is held.
    pub detail: String,
    pub role: Role,
    /// Corner radius of the hover highlight; `None`: no highlight.
    pub glow: Option<f32>,
    /// A slider's value.
    pub value: f32,
    /// Shown in a bubble while hovering.
    pub tip: Option<String>,
    /// Can be dragged along the bar.
    pub drag: Option<String>,
    /// Something of the stash that can be dragged into other programs.
    pub take: Option<u64>,
    /// The sprite that gives way when this is pressed.
    pub pic: Option<String>,
    /// False when the control is disabled (read-only / non-interactive in UIA).
    pub enabled: bool,
    /// Validation or capability error text surfaced to UIA.
    pub error: Option<String>,
    /// Additional status text (capability state or diagnostic value) for UIA.
    pub state_text: Option<String>,
}

/// A picture that keeps its identity between redraws, so it can glide to its new place.
#[derive(Clone)]
pub struct Sprite {
    pub key: String,
    pub r: Rect,
    pub draw: Drawn,
    /// Grows when the pointer comes near.
    pub magnify: bool,
}
#[derive(Clone)]
pub enum Drawn {
    Icon(Rc<Bitmap>, f32),
    /// Name to take a letter from while there is no icon.
    Letter(String),
    Dot(Color),
    /// The mark of Start.
    Mark,
}
impl PartialEq for Drawn {
    fn eq(&self, o: &Self) -> bool {
        match (self, o) {
            (Drawn::Icon(a, x), Drawn::Icon(b, y)) => Rc::ptr_eq(a, b) && x == y,
            (Drawn::Letter(a), Drawn::Letter(b)) => a == b,
            (Drawn::Dot(a), Drawn::Dot(b)) => a == b,
            (Drawn::Mark, Drawn::Mark) => true,
            _ => false,
        }
    }
}

/// Everything a view declares besides what it paints.
#[derive(Default, Clone)]
pub struct Out {
    pub spots: Vec<Spot>,
    /// Where the scrolled part goes and how tall it is.
    pub body: Option<(Rect, f32)>,
    pub caret: Option<Rect>,
    /// The selection frame; it glides between places.
    pub ring: Option<(Rect, f32)>,
    pub sprites: Vec<Sprite>,
    pub wave: Option<(Rect, Color)>,
    pub thumbs: Vec<(isize, Rect)>,
    /// Text too long for its place: it scrolls by.
    pub marquee: Option<(Rect, String, TextStyle)>,
    /// Text fields: where the text starts, how wide it is, its size.
    pub edits: Vec<(Field, Rect, f32)>,
}

pub struct Ui<'a, 'p> {
    pub p: &'a mut Painter<'p>,
    pub st: &'a State,
    pub c: Palette,
    pub tokens: DesignTokens,
    pub out: Out,
    pub ctx: Ctx,
}

/// What depends on the screen the view is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ctx {
    /// How many app buttons fit in the bar.
    pub apps: usize,
    pub monitor: isize,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Normal,
    Quiet,
}

impl<'a, 'p> Ui<'a, 'p> {
    pub fn new(p: &'a mut Painter<'p>, st: &'a State, ctx: Ctx) -> Self {
        let tokens = DesignTokens::for_look_with_system(&st.cfg.look, st.pal.dark, Some(st.accent), false, !st.look.animations, p.scale);
        Ui { p, st, c: st.pal, tokens, out: Out::default(), ctx }
    }
    pub fn with_tokens(p: &'a mut Painter<'p>, st: &'a State, ctx: Ctx, tokens: DesignTokens) -> Self {
        Ui { p, st, c: tokens.palette, tokens, out: Out::default(), ctx }
    }
    pub fn style(size: f32, weight: u16, color: Color, align: Align) -> TextStyle {
        TextStyle { size, weight, align, color, wrap: false }
    }
    pub fn text(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        self.p.text(s, r, Self::style(size, weight, color, Align::Left));
    }
    pub fn center(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        self.p.text(s, r, Self::style(size, weight, color, Align::Center));
    }
    pub fn right(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        self.p.text(s, r, Self::style(size, weight, color, Align::Right));
    }
    /// Wrapped text. Returns its height.
    pub fn para(&self, s: &str, r: Rect, size: f32, color: Color) -> f32 {
        let h = self.p.shared().measure(s, size, 400, Some(r.w)).1;
        self.p.text(s, rect(r.x, r.y, r.w, h.min(r.h) + 1.0), TextStyle { size, weight: 400, align: Align::Left, color, wrap: true });
        h
    }
    pub fn card(&self, r: Rect) {
        self.p.fill(r, 16.0, self.c.card);
    }
    /// Make an area clickable.
    pub fn spot(&mut self, r: Rect, label: &str, glow: f32, act: Act) -> &mut Spot {
        self.out.spots.push(Spot {
            r,
            act,
            alt: Act::None,
            label: label.into(),
            detail: String::new(),
            role: Role::Button,
            glow: Some(glow),
            value: 0.0,
            tip: None,
            drag: None,
            take: None,
            pic: None,
            enabled: true,
            error: None,
            state_text: None,
        });
        self.out.spots.last_mut().unwrap()
    }
    #[cfg(test)]
    pub fn focus_ring(&self, r: Rect, radius: f32) {
        let fm = self.tokens.focus_ring;
        let ring = r.inset(-fm.offset, -fm.offset);
        self.p.stroke(ring, radius + fm.radius_pad, fm.width, self.tokens.border_focus);
    }
    #[cfg(test)]
    pub fn disabled_button(&mut self, r: Rect, glyph: Option<char>, label: &str, reason: Option<&str>) -> &mut Spot {
        let q = (r.h / 2.0).min(self.tokens.radius_md);
        self.p.fill(r, q, self.tokens.surface_base);
        self.p.stroke(r, q, self.tokens.border_width, self.tokens.border);
        let fg = self.tokens.disabled;
        match glyph {
            Some(gl) if label.is_empty() => self.p.icon(gl, r, 14.0, fg),
            Some(gl) => {
                let w = self.p.measure(label, self.tokens.font_md, 600) + 22.0;
                let mut row = r.center(w.min(r.w - self.tokens.space_md), r.h);
                self.p.icon(gl, row.cut_left(16.0), 14.0, fg);
                row.cut_left(6.0);
                self.text(label, row, self.tokens.font_md, 600, fg);
            }
            None => self.center(label, r.inset(self.tokens.space_sm, 0.0), self.tokens.font_md, 600, fg),
        }
        let s = self.spot(r, label, q, Act::None);
        s.glow = None;
        s.enabled = false;
        s.state_text = reason.map(str::to_string);
        s.tip = reason.map(str::to_string);
        s
    }
    #[cfg(test)]
    pub fn error_banner(&self, r: Rect, message: &str) {
        let radius = self.tokens.radius_md.min(r.h / 2.0);
        self.p.fill(r, radius, self.tokens.bad.alpha(if self.tokens.high_contrast { 0.25 } else { 0.14 }));
        self.p.stroke(r, radius, self.tokens.border_width, self.tokens.bad);
        let mut a = r.inset(self.tokens.space_md, 0.0);
        self.p.icon(g::INFO, a.cut_left(18.0), 14.0, self.tokens.bad);
        a.cut_left(self.tokens.space_sm);
        self.text(message, a, self.tokens.font_sm, 600, self.tokens.text_primary);
    }
    pub fn capability_badge(&mut self, r: Rect, status: CapabilityStatus, label: &str, fallback_act: Option<Act>) -> &mut Spot {
        let (tone, state_label, interactive) = match status {
            CapabilityStatus::Supported => (self.tokens.good, None, false),
            CapabilityStatus::Limited(reason) => (self.tokens.warn, Some(reason), fallback_act.is_some()),
            CapabilityStatus::FallbackSettings(uri) => (self.tokens.accent, Some(uri), fallback_act.is_some()),
            CapabilityStatus::Unavailable(reason) => (self.tokens.disabled, Some(reason), false),
        };
        let q = (r.h / 2.0).min(self.tokens.radius_sm);
        let bg = if self.tokens.high_contrast { self.tokens.surface_raised } else { tone.alpha(0.16) };
        self.p.fill(r, q, bg);
        self.p.stroke(r, q, self.tokens.border_width, tone);
        let fg = if matches!(status, CapabilityStatus::Unavailable(_)) { self.tokens.disabled } else { self.tokens.text_primary };
        self.center(label, r.inset(self.tokens.space_sm, 0.0), self.tokens.font_sm, 600, fg);
        let act = if interactive { fallback_act.unwrap_or(Act::None) } else { Act::None };
        let s = self.spot(r, label, q, act);
        s.role = Role::Badge;
        s.enabled = interactive;
        if !interactive {
            s.glow = None;
        }
        s.state_text = state_label.map(str::to_string);
        if let Some(reason) = status.reason() {
            s.tip = Some(reason.to_string());
        }
        s
    }
    pub fn diagnostic_row(&mut self, r: Rect, name: &str, value: &str, ok: Option<bool>) -> &mut Spot {
        self.p.fill(r, self.tokens.radius_md, self.tokens.surface_base);
        self.p.stroke(r, self.tokens.radius_md, self.tokens.border_width, self.tokens.border);
        let mut a = r.inset(self.tokens.space_lg, 0.0);
        if let Some(good) = ok {
            let dot = a.cut_left(10.0);
            self.p.circle(dot.cx(), dot.cy(), 4.0, if good { self.tokens.good } else { self.tokens.warn });
            a.cut_left(self.tokens.space_sm);
        }
        let val_w = (self.p.measure(value, self.tokens.font_sm, 600) + self.tokens.space_sm).min(a.w * 0.55);
        let val_rect = a.cut_right(val_w);
        self.text(name, a, self.tokens.font_md, 400, self.tokens.text_dim);
        self.right(value, val_rect, self.tokens.font_sm, 600, self.tokens.text_primary);
        let s = self.spot(r, name, self.tokens.radius_md, Act::None);
        s.role = Role::Diagnostic;
        s.glow = None;
        s.detail = value.to_string();
        s.state_text = Some(value.to_string());
        s
    }
    pub fn icon_button(&mut self, r: Rect, glyph: char, label: &str, act: Act) -> &mut Spot {
        self.p.icon(glyph, r, 15.0, self.c.dim);
        self.spot(r, label, r.h / 2.0, act)
    }
    pub fn button(&mut self, r: Rect, glyph: Option<char>, label: &str, kind: Kind, act: Act) -> &mut Spot {
        let (bg, fg) = match kind {
            Kind::Primary => (self.c.accent, self.c.on_accent),
            Kind::Normal => (self.c.track, self.c.text),
            Kind::Quiet => (Color::BLACK.alpha(0.0), self.c.dim),
        };
        let q = (r.h / 2.0).min(14.0);
        self.p.fill(r, q, bg);
        match glyph {
            Some(gl) if label.is_empty() => self.p.icon(gl, r, 14.0, fg),
            Some(gl) => {
                let w = self.p.measure(label, 13.0, 600) + 22.0;
                let mut row = r.center(w.min(r.w - 12.0), r.h);
                self.p.icon(gl, row.cut_left(16.0), 14.0, fg);
                row.cut_left(6.0);
                self.text(label, row, 13.0, 600, fg);
            }
            None => self.center(label, r.inset(8.0, 0.0), 13.0, 600, fg),
        }
        self.spot(r, label, q, act)
    }
    /// The whole row is interactive. Padding positions only the switch itself.
    pub fn toggle(&mut self, r: Rect, pad: f32, radius: f32, on: bool, label: &str, act: Act) {
        self.draw_toggle(r, pad, on);
        self.spot(r, label, radius, act).role = Role::Toggle(on);
    }
    fn draw_toggle(&self, r: Rect, pad: f32, on: bool) {
        let t = rect(r.right() - pad - 42.0, r.cy() - 12.0, 42.0, 24.0);
        self.p.fill(t, 12.0, if on { self.c.accent } else { self.c.track });
        let x = if on { t.right() - 12.0 } else { t.x + 12.0 };
        self.p.circle(x, t.cy(), 8.5, if on { self.c.on_accent } else { self.c.dim });
    }
    /// A thick slider with an icon inside.
    pub fn slider(&mut self, r: Rect, value: f32, glyph: Option<char>, label: &str, slide: Slide) {
        let v = value.clamp(0.0, 1.0);
        let q = r.h / 2.0;
        self.p.fill(r, q, self.c.track);
        let fill = rect(r.x, r.y, (r.h + (r.w - r.h) * v).max(r.h), r.h);
        self.p.fill(fill, q, self.c.accent);
        if let Some(gl) = glyph {
            self.p.icon(gl, rect(r.x, r.y, r.h, r.h), (r.h * 0.44).min(17.0), self.c.on_accent);
        }
        let s = self.spot(r, label, q, Act::Slide(slide));
        s.role = Role::Slider;
        s.glow = None;
        s.value = v;
    }
    pub fn segments(&mut self, r: Rect, items: &[(String, bool, Act)]) {
        self.p.fill(r, 12.0, self.c.well);
        let cells = r.inset(3.0, 3.0).columns(items.len(), 3.0);
        for ((label, on, act), cell) in items.iter().zip(cells) {
            if *on {
                self.p.fill(cell, 9.5, self.c.raised);
            }
            self.center(label, cell.inset(4.0, 0.0), 12.5, if *on { 600 } else { 400 }, if *on { self.c.text } else { self.c.dim });
            let s = self.spot(cell, label, 9.5, act.clone());
            s.role = Role::Radio(*on);
        }
    }
    pub fn field(&mut self, r: Rect, f: Field, placeholder: &str, glyph: Option<char>, size: f32) {
        let on = self.st.field == Some(f);
        self.p.fill(r, (r.h / 2.0).min(14.0), if on { self.c.raised } else { self.c.well });
        let mut a = r.inset(14.0, 0.0);
        if let Some(gl) = glyph {
            self.p.icon(gl, a.cut_left(18.0), 15.0, self.c.dim);
            a.cut_left(8.0);
        }
        let s = self.spot(r, placeholder, 14.0, Act::Field(f));
        s.role = Role::Field;
        s.glow = None;
        self.edit(a, f, placeholder, size);
    }
    /// The text of a field, its selection, inline IME composition and caret.
    pub fn edit(&mut self, a: Rect, f: Field, placeholder: &str, size: f32) {
        let empty = Default::default();
        let t = self.st.drafts.get(&f).unwrap_or(&empty);
        let on = self.st.field == Some(f);
        let secret = f == Field::WifiPassword;
        let mask = |s: String| if secret { "•".repeat(s.chars().count()) } else { s };
        let shown = mask(if on { t.display_text() } else { t.text.clone() });
        if shown.is_empty() {
            self.text(placeholder, a, size, 400, self.c.faint);
        }
        let x = |at: usize| {
            let prefix: String = shown.chars().take(at).collect();
            self.p.measure(&prefix, size, 400)
        };
        let caret = x(if on { t.display_caret() } else { t.caret });
        let preedit = on.then(|| t.preedit_range()).flatten().map(|(l, r)| (x(l), x(r)));
        let marked = if preedit.is_some() {
            None
        } else {
            let m = t.selection();
            (m.0 != m.1).then(|| (x(m.0), x(m.1)))
        };
        // Keep the caret in view.
        let shift = (caret - a.w + 4.0).max(0.0);
        self.out.edits.push((f, rect(a.x - shift, a.y, a.w + shift, a.h), size));
        self.p.clip(a.inset(-1.0, 0.0));
        if let Some((l, r)) = marked.filter(|_| on) {
            self.p.fill(rect(a.x + l - shift, a.cy() - size * 0.75, r - l, size * 1.5), 4.0, self.c.accent.alpha(0.35));
        }
        if !shown.is_empty() {
            self.text(&shown, rect(a.x - shift, a.y, a.w + shift + 1000.0, a.h), size, 400, self.c.text);
        }
        if let Some((l, r)) = preedit {
            let y = a.cy() + size * 0.65;
            self.p.fill(rect(a.x + l - shift, y, (r - l).max(2.0), 1.5), 0.75, self.c.accent.alpha(0.85));
        }
        self.p.unclip();
        if on {
            self.out.caret = Some(rect(a.x + caret - shift, a.cy() - size * 0.7, 1.6, size * 1.4));
        }
    }
    /// Draw an app or file picture, or its first letter until it arrives.
    pub fn picture(&self, i: &IconRef, r: Rect) {
        // Out of sight there is no need to load anything either.
        if !self.p.sees(r) {
            return;
        }
        match i {
            IconRef::Glyph(gl) => self.p.icon(*gl, r, r.h * 0.56, self.c.text),
            IconRef::App(k) | IconRef::File(k) => match self.st.icon(k) {
                Some(b) => self.p.image_fit(&b, r, 1.0),
                None => letter(self.p, &self.c, &self.st.app_name(k), r),
            },
        }
    }
    /// Who a notification is from: their picture with the app in the corner, or just the app.
    pub fn sender(&self, n: &goat_platform::notify::Note, r: Rect) {
        let app = if n.aumid.is_empty() { IconRef::Glyph(g::BELL) } else { IconRef::App(self.st.sender(n)) };
        match n.face.as_ref().filter(|_| self.p.sees(r)).and_then(|f| Some((self.st.icon(&format!("{}{}", crate::icons::FACE, f.path))?, f.round))) {
            Some((b, round)) => {
                self.p.image(&b, r, if round { r.h / 2.0 } else { r.h * 0.26 }, 1.0);
                if !n.aumid.is_empty() {
                    let s = (r.h * 0.5).round();
                    self.picture(&app, rect(r.right() - s + 3.0, r.bottom() - s + 3.0, s, s));
                }
            }
            None => self.picture(&app, r),
        }
    }
    pub fn empty(&self, r: Rect, glyph: char, title: &str, sub: &str) {
        let a = r.center(r.w - 40.0, 78.0);
        self.p.icon(glyph, rect(a.x, a.y, a.w, 26.0), 22.0, self.c.faint);
        self.center(title, rect(a.x, a.y + 32.0, a.w, 20.0), 13.0, 600, self.c.dim);
        self.center(sub, rect(a.x, a.y + 52.0, a.w, 18.0), 12.0, 400, self.c.faint);
    }
}

pub fn letter(p: &Painter, c: &Palette, name: &str, r: Rect) {
    p.fill(r, r.h * 0.26, c.track);
    let l: String = name.chars().next().unwrap_or('?').to_uppercase().collect();
    p.text(&l, r, Ui::style(r.h * 0.5, 600, c.dim, Align::Center));
}

pub fn draw_sprite(p: &Painter, c: &Palette, d: &Drawn, r: Rect) {
    match d {
        Drawn::Icon(b, o) => p.image_fit(b, r, *o),
        Drawn::Letter(n) => letter(p, c, n, r),
        Drawn::Dot(col) => p.fill(r, r.h / 2.0, *col),
        // Four drops around a point.
        Drawn::Mark => {
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let s = r.h * 0.285;
                let q = rect(r.cx() + if dx < 0.0 { -s - 1.0 } else { 1.0 }, r.cy() + if dy < 0.0 { -s - 1.0 } else { 1.0 }, s, s);
                p.fill(q, s * 0.38, if dx * dy > 0.0 { c.accent } else { c.accent.mix(c.text, 0.55) });
            }
        }
    }
}

/// `1,5 GB` style, short.
pub fn bytes(n: u64) -> String {
    let n = n as f64;
    let (v, u) = match n {
        n if n >= 1e12 => (n / 1099511627776.0, "TB"),
        n if n >= 1e9 => (n / 1073741824.0, "GB"),
        n if n >= 1e6 => (n / 1048576.0, "MB"),
        _ => (n / 1024.0, "KB"),
    };
    let s = if v >= 100.0 || u == "KB" { format!("{v:.0}") } else { format!("{v:.1}") };
    format!("{} {}", if goat_core::i18n::decimal_comma() { s.replace('.', ",") } else { s }, goat_core::i18n::tr(u))
}

/// Keyboard navigation key events handled by [`FocusRing`].
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusKey {
    Tab,
    BackTab,
    Escape,
    Enter,
    Space,
}

/// Result of handling a focus key event.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusNav {
    Focus(usize),
    Activate(usize),
    Close,
    None,
}

/// Computes the next index in a wrap-around focus loop for `count` items.
#[cfg(test)]
pub fn next_focus(current: Option<usize>, count: usize, backward: bool) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match current {
        None => if backward { count - 1 } else { 0 },
        Some(i) => {
            let i = i.min(count - 1);
            if backward {
                (i + count - 1) % count
            } else {
                (i + 1) % count
            }
        }
    })
}

/// Computes the next focusable enabled index with Tab/Shift+Tab wrap-around.
#[cfg(test)]
pub fn next_enabled_focus(current: Option<usize>, enabled: &[bool], backward: bool) -> Option<usize> {
    let count = enabled.len();
    if count == 0 || !enabled.iter().any(|&e| e) {
        return None;
    }
    let mut candidate = current;
    for _ in 0..count {
        let next = next_focus(candidate, count, backward)?;
        if enabled[next] {
            return Some(next);
        }
        candidate = Some(next);
    }
    None
}

/// Stateful keyboard focus loop over a page's controls (Tab/Shift+Tab wrap-around, Escape close, Enter/Space activate).
#[cfg(test)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FocusRing {
    pub focused: Option<usize>,
    pub enabled: Vec<bool>,
}

#[cfg(test)]
impl FocusRing {
    pub fn new(count: usize) -> Self {
        Self { focused: None, enabled: vec![true; count] }
    }

    pub fn from_spots(spots: &[Spot]) -> Self {
        Self {
            focused: None,
            enabled: spots.iter().map(|s| s.enabled && !matches!(s.role, Role::Badge | Role::Diagnostic)).collect(),
        }
    }

    pub fn step(&mut self, backward: bool) -> Option<usize> {
        self.focused = next_enabled_focus(self.focused, &self.enabled, backward);
        self.focused
    }

    pub fn handle_key(&mut self, key: FocusKey) -> FocusNav {
        match key {
            FocusKey::Tab => self.step(false).map_or(FocusNav::None, FocusNav::Focus),
            FocusKey::BackTab => self.step(true).map_or(FocusNav::None, FocusNav::Focus),
            FocusKey::Escape => {
                self.focused = None;
                FocusNav::Close
            }
            FocusKey::Enter | FocusKey::Space => match self.focused {
                Some(i) if self.enabled.get(i).copied().unwrap_or(false) => FocusNav::Activate(i),
                _ => FocusNav::None,
            },
        }
    }

    pub fn clear(&mut self) {
        self.focused = None;
    }
}

#[cfg(test)]
pub(crate) fn with_test_gfx<R: Send + 'static>(f: impl FnOnce(&Rc<goat_compose::Gfx>) -> R + Send + 'static) -> R {
    use std::sync::{mpsc, OnceLock};
    type Job = Box<dyn FnOnce(&Rc<goat_compose::Gfx>) + Send + 'static>;
    static TX: OnceLock<mpsc::Sender<Job>> = OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::spawn(move || {
            use windows::Win32::System::WinRT::*;
            unsafe {
                RoInitialize(RO_INIT_SINGLETHREADED).expect("initialize WinRT for graphics tests");
            }
            let queue = DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            };
            let _queue = unsafe { CreateDispatcherQueueController(queue) }.expect("create test dispatcher");
            let gfx = goat_compose::Gfx::new().expect("test Gfx::new");
            while let Ok(job) = rx.recv() {
                job(&gfx);
            }
        });
        tx
    });
    let (res_tx, res_rx) = mpsc::sync_channel(1);
    tx.send(Box::new(move |gfx| {
        // Re-raise assertions on the calling test without losing the shared graphics thread.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(gfx)));
        let _ = res_tx.send(result);
    }))
    .expect("test Gfx worker alive");
    match res_rx.recv().expect("test Gfx result") {
        Ok(value) => value,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use goat_core::edit::TextBox;

    #[test]
    fn focus_loop_wraps_forward_and_backward() {
        assert_eq!(next_focus(None, 0, false), None);
        assert_eq!(next_focus(None, 3, false), Some(0));
        assert_eq!(next_focus(None, 3, true), Some(2));
        assert_eq!(next_focus(Some(0), 3, false), Some(1));
        assert_eq!(next_focus(Some(2), 3, false), Some(0));
        assert_eq!(next_focus(Some(0), 3, true), Some(2));
        assert_eq!(next_focus(Some(1), 3, true), Some(0));
    }

    #[test]
    fn focus_ring_skips_disabled_items_handles_escape_and_enter() {
        let mut ring = FocusRing { focused: None, enabled: vec![true, false, true] };
        assert_eq!(ring.handle_key(FocusKey::Enter), FocusNav::None);
        assert_eq!(ring.handle_key(FocusKey::Tab), FocusNav::Focus(0));
        assert_eq!(ring.handle_key(FocusKey::Enter), FocusNav::Activate(0));
        assert_eq!(ring.handle_key(FocusKey::Tab), FocusNav::Focus(2));
        assert_eq!(ring.handle_key(FocusKey::Space), FocusNav::Activate(2));
        assert_eq!(ring.handle_key(FocusKey::Tab), FocusNav::Focus(0));
        assert_eq!(ring.handle_key(FocusKey::BackTab), FocusNav::Focus(2));
        assert_eq!(ring.handle_key(FocusKey::Escape), FocusNav::Close);
        assert_eq!(ring.focused, None);

        let mut new_ring = FocusRing::new(2);
        assert_eq!(new_ring.step(false), Some(0));
        new_ring.clear();
        assert_eq!(new_ring.focused, None);

        let mut all_disabled = FocusRing { focused: None, enabled: vec![false, false] };
        assert_eq!(all_disabled.handle_key(FocusKey::Tab), FocusNav::None);
    }

    #[test]
    fn disabled_button_error_banner_and_focus_ring_render_cleanly() {
        let (len, enabled, state_text, ring_enabled) = with_test_gfx(|gfx| {
            let look = goat_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
            let st = State::new(Default::default(), look);
            let ctx = Ctx { apps: 0, monitor: 1, w: 400.0, h: 200.0 };
            let mut spots = vec![];
            gfx.offscreen(400, 200, 1.0, |p| {
                let mut ui = Ui::with_tokens(p, &st, ctx, st.design_tokens(1.0));
                ui.disabled_button(rect(10.0, 10.0, 120.0, 32.0), Some(g::POWER), "Locked", Some("Requires elevation"));
                ui.focus_ring(rect(10.0, 10.0, 120.0, 32.0), 8.0);
                ui.error_banner(rect(10.0, 56.0, 260.0, 34.0), "Something went wrong");
                spots = ui.out.spots;
            })
            .unwrap();
            let ring = FocusRing::from_spots(&spots);
            (spots.len(), spots[0].enabled, spots[0].state_text.clone(), ring.enabled)
        });
        assert_eq!(len, 1);
        assert!(!enabled);
        assert_eq!(state_text.as_deref(), Some("Requires elevation"));
        assert_eq!(ring_enabled, vec![false]);
    }

    #[test]
    fn vietnamese_ime_composition_and_commit_stay_intact() {
        let mut tb = TextBox::new("gõ ");
        tb.set_preedit("vie", 3);
        assert!(tb.composing());
        assert_eq!(tb.display_text(), "gõ vie");
        assert_eq!(tb.preedit_range(), Some((3, 6)));

        tb.set_preedit("việt", 4);
        assert_eq!(tb.display_text(), "gõ việt");
        assert_eq!(tb.display_caret(), 7);

        tb.commit_preedit("việt");
        assert!(!tb.composing());
        assert_eq!(tb.text, "gõ việt");
        assert_eq!(tb.caret, 7);
    }
}
