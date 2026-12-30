//! When to look at something that cannot say that it has changed, but leaves a mark somewhere when it does,
//! plus the unified design-system tokens shared across Shell views and controls.

use crate::color::{rgb, Color, Palette};
use crate::config::{Look, Theme};
use std::time::Duration;

/// So many looks follow a change: the mark may be there a moment before the thing itself.
const AFTER: u32 = 2;
/// And after so many turns without one there is a look anyway, in case the mark is wrong.
const ANYWAY: u32 = 40;

/// Asked once every turn, with the mark as it is now.
pub struct Looks<M> {
    mark: Option<M>,
    more: u32,
    skipped: u32,
}
impl<M> Default for Looks<M> {
    fn default() -> Self {
        Looks { mark: None, more: 0, skipped: 0 }
    }
}
impl<M: PartialEq> Looks<M> {
    /// Is it worth a look? Without a mark it always is.
    pub fn due(&mut self, mark: Option<M>) -> bool {
        if mark.is_none() || mark != self.mark {
            self.mark = mark;
            self.more = AFTER;
        } else if self.more > 0 {
            self.more -= 1;
        } else if self.skipped < ANYWAY {
            self.skipped += 1;
            return false;
        }
        self.skipped = 0;
        true
    }
    /// The last look was not the whole truth, or something is about to change.
    pub fn again(&mut self) {
        self.more = self.more.max(1);
    }
}

/// Converts a device-independent pixel (DIP) measurement into whole physical pixels for `dpi_scale`.
pub fn scaled_px(dip: f32, dpi_scale: f32) -> f32 {
    let scale = if dpi_scale.is_finite() && dpi_scale > 0.0 { dpi_scale.clamp(0.5, 4.0) } else { 1.0 };
    if dip.is_finite() {
        (dip * scale).round()
    } else {
        0.0
    }
}

/// Canonical motion durations (80..=300 ms when animations are enabled, collapsing to 0 ms when
/// `reduced_motion == true`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MotionTokens {
    pub hover_ms: u32,
    pub tooltip_ms: u32,
    pub button_ms: u32,
    pub panel_ms: u32,
    pub complex_ms: u32,
}

impl MotionTokens {
    pub const ZERO: Self = Self { hover_ms: 0, tooltip_ms: 0, button_ms: 0, panel_ms: 0, complex_ms: 0 };

    pub const STANDARD: Self = Self { hover_ms: 100, tooltip_ms: 130, button_ms: 110, panel_ms: 180, complex_ms: 250 };

    pub const fn new(reduced_motion: bool) -> Self {
        if reduced_motion {
            Self::ZERO
        } else {
            Self::STANDARD
        }
    }

    pub const fn hover(self) -> Duration {
        Duration::from_millis(self.hover_ms as u64)
    }

    pub const fn tooltip(self) -> Duration {
        Duration::from_millis(self.tooltip_ms as u64)
    }

    pub const fn button(self) -> Duration {
        Duration::from_millis(self.button_ms as u64)
    }

    pub const fn panel(self) -> Duration {
        Duration::from_millis(self.panel_ms as u64)
    }

    pub const fn complex(self) -> Duration {
        Duration::from_millis(self.complex_ms as u64)
    }
}

impl Default for MotionTokens {
    fn default() -> Self {
        Self::STANDARD
    }
}

/// Focus ring geometry and contrast requirements.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FocusRingMetrics {
    pub width: f32,
    pub offset: f32,
    pub radius_pad: f32,
    pub min_contrast: f32,
}

impl FocusRingMetrics {
    pub const fn new(high_contrast: bool) -> Self {
        if high_contrast {
            Self { width: 2.5, offset: 2.0, radius_pad: 2.0, min_contrast: 7.0 }
        } else {
            Self { width: 2.0, offset: 1.5, radius_pad: 1.5, min_contrast: 3.0 }
        }
    }
}

/// Unified design tokens derived from `Look` / `Palette` / `Theme` and system accessibility state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DesignTokens {
    pub dark: bool,
    pub high_contrast: bool,
    pub reduced_motion: bool,
    pub dpi_scale: f32,
    pub palette: Palette,
    // Surface hierarchy
    pub surface_base: Color,
    pub surface_raised: Color,
    pub surface_overlay: Color,
    pub border: Color,
    pub border_focus: Color,
    // Text hierarchy
    pub text_primary: Color,
    pub text_dim: Color,
    pub text_faint: Color,
    pub on_accent: Color,
    // Semantic colors
    pub accent: Color,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
    pub disabled: Color,
    // Radii / spacing / elevation
    pub radius_sm: f32,
    pub radius_md: f32,
    pub radius_lg: f32,
    pub space_xs: f32,
    pub space_sm: f32,
    pub space_md: f32,
    pub space_lg: f32,
    pub border_width: f32,
    pub elevation_sm: f32,
    pub elevation_lg: f32,
    // Typography scale (DIPs)
    pub font_sm: f32,
    pub font_md: f32,
    pub font_lg: f32,
    pub font_title: f32,
    // Focus & motion
    pub focus_ring: FocusRingMetrics,
    pub motion: MotionTokens,
}

impl DesignTokens {
    /// Builds tokens for `look`, defaulting `Theme::Auto` to dark when no system preference is passed.
    pub fn for_look(look: &Look, high_contrast: bool, reduced_motion: bool, dpi_scale: f32) -> Self {
        Self::for_look_with_system(look, true, None, high_contrast, reduced_motion, dpi_scale)
    }

    /// Builds tokens for `look` using explicit system dark mode and optional Windows accent color.
    pub fn for_look_with_system(
        look: &Look,
        system_dark: bool,
        system_accent: Option<Color>,
        high_contrast: bool,
        reduced_motion: bool,
        dpi_scale: f32,
    ) -> Self {
        let dark = match look.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::Auto => system_dark,
        };
        let default_accent = rgb(0x7aa2f7);
        let accent = match look.accent.as_str() {
            "" => system_accent.unwrap_or(default_accent),
            "windows" => system_accent.unwrap_or(default_accent),
            hex => Color::parse(hex).unwrap_or(default_accent),
        };
        let pal = Palette::new(dark, accent, look.tint);
        Self::from_palette(pal, high_contrast, reduced_motion, dpi_scale)
    }

    /// Derives `DesignTokens` from an already constructed [`Palette`].
    pub fn from_palette(pal: Palette, high_contrast: bool, reduced_motion: bool, dpi_scale: f32) -> Self {
        let scale = if dpi_scale.is_finite() && dpi_scale > 0.0 { dpi_scale.clamp(0.5, 4.0) } else { 1.0 };
        let focus_ring = FocusRingMetrics::new(high_contrast);
        let motion = MotionTokens::new(reduced_motion);

        if high_contrast {
            let (surface_base, surface_raised, surface_overlay, border, border_focus, text_primary, text_dim, text_faint, accent, on_accent, good, warn, bad, disabled) =
                if pal.dark {
                    (
                        Color::BLACK,
                        rgb(0x141414),
                        Color::BLACK,
                        Color::WHITE,
                        rgb(0xffff00),
                        Color::WHITE,
                        rgb(0xe5e5e5),
                        rgb(0xbcbcbc),
                        rgb(0x1aebff),
                        Color::BLACK,
                        rgb(0x3ff23f),
                        rgb(0xffff00),
                        rgb(0xff6b6b),
                        rgb(0x9e9e9e),
                    )
                } else {
                    (
                        Color::WHITE,
                        rgb(0xf2f2f2),
                        Color::WHITE,
                        Color::BLACK,
                        rgb(0x000080),
                        Color::BLACK,
                        rgb(0x1a1a1a),
                        rgb(0x3d3d3d),
                        rgb(0x00009f),
                        Color::WHITE,
                        rgb(0x006400),
                        rgb(0x7c4a00),
                        rgb(0xa80000),
                        rgb(0x595959),
                    )
                };
            let hc_palette = Palette {
                dark: pal.dark,
                text: text_primary,
                dim: text_dim,
                faint: text_faint,
                card: surface_raised,
                track: if pal.dark { rgb(0x262626) } else { rgb(0xe0e0e0) },
                well: surface_base,
                raised: surface_raised,
                glow: accent.alpha(0.25),
                line: border,
                accent,
                on_accent,
                tint: (surface_overlay, surface_overlay),
                solid: surface_base,
                rim: border,
                good,
                warn,
                bad,
            };
            return Self {
                dark: pal.dark,
                high_contrast: true,
                reduced_motion,
                dpi_scale: scale,
                palette: hc_palette,
                surface_base,
                surface_raised,
                surface_overlay,
                border,
                border_focus,
                text_primary,
                text_dim,
                text_faint,
                on_accent,
                accent,
                good,
                warn,
                bad,
                disabled,
                radius_sm: 8.0,
                radius_md: 12.0,
                radius_lg: 16.0,
                space_xs: 4.0,
                space_sm: 8.0,
                space_md: 12.0,
                space_lg: 16.0,
                border_width: 2.0,
                elevation_sm: 0.0,
                elevation_lg: 0.0,
                font_sm: 11.5,
                font_md: 13.0,
                font_lg: 15.0,
                font_title: 20.0,
                focus_ring,
                motion,
            };
        }

        let disabled = if pal.dark { Color::WHITE.alpha(0.32) } else { Color::BLACK.alpha(0.36) };
        let border_focus = if pal.accent.contrast(pal.solid) >= focus_ring.min_contrast { pal.accent } else { pal.text };
        Self {
            dark: pal.dark,
            high_contrast: false,
            reduced_motion,
            dpi_scale: scale,
            palette: pal,
            surface_base: pal.card,
            surface_raised: pal.raised,
            surface_overlay: pal.tint.0,
            border: pal.line,
            border_focus,
            text_primary: pal.text,
            text_dim: pal.dim,
            text_faint: pal.faint,
            on_accent: pal.on_accent,
            accent: pal.accent,
            good: pal.good,
            warn: pal.warn,
            bad: pal.bad,
            disabled,
            radius_sm: 8.0,
            radius_md: 12.0,
            radius_lg: 16.0,
            space_xs: 4.0,
            space_sm: 8.0,
            space_md: 12.0,
            space_lg: 16.0,
            border_width: 1.0,
            elevation_sm: 4.0,
            elevation_lg: 12.0,
            font_sm: 11.5,
            font_md: 13.0,
            font_lg: 15.0,
            font_title: 20.0,
            focus_ring,
            motion,
        }
    }

    pub fn px(&self, dip: f32) -> f32 {
        scaled_px(dip, self.dpi_scale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn turns(l: &mut Looks<u32>, mark: Option<u32>, n: usize) -> usize {
        (0..n).filter(|_| l.due(mark)).count()
    }
    #[test]
    fn nothing_new_is_not_looked_at() {
        let mut l = Looks::default();
        assert!(l.due(Some(1)), "the first time there is always something to see");
        assert_eq!(turns(&mut l, Some(1), 40), AFTER as usize);
        assert!(l.due(Some(2)), "a change is seen in the same turn");
    }
    #[test]
    fn a_wrong_mark_only_delays() {
        let mut l = Looks::default();
        turns(&mut l, Some(1), 1 + AFTER as usize);
        assert_eq!(turns(&mut l, Some(1), ANYWAY as usize), 0);
        assert!(l.due(Some(1)));
        assert_eq!(turns(&mut l, Some(1), ANYWAY as usize), 0, "one look, then it is quiet again");
        assert_eq!(turns(&mut l, None, 5), 5, "no mark, no shortcut");
    }
    #[test]
    fn an_unfinished_look_is_repeated() {
        let mut l = Looks::default();
        turns(&mut l, Some(1), 10);
        for _ in 0..5 {
            l.again();
            assert!(l.due(Some(1)));
        }
        assert!(!l.due(Some(1)));
    }

    #[test]
    fn design_tokens_support_dark_light_and_system_themes() {
        let dark_look = Look { theme: Theme::Dark, ..Look::default() };
        let light_look = Look { theme: Theme::Light, ..Look::default() };
        let auto_look = Look { theme: Theme::Auto, ..Look::default() };

        let d = DesignTokens::for_look(&dark_look, false, false, 1.0);
        let l = DesignTokens::for_look(&light_look, false, false, 1.0);
        let a_dark = DesignTokens::for_look_with_system(&auto_look, true, None, false, false, 1.0);
        let a_light = DesignTokens::for_look_with_system(&auto_look, false, None, false, false, 1.0);

        assert!(d.dark && !l.dark);
        assert!(a_dark.dark && !a_light.dark);
        assert_eq!(d.text_primary.contrast(d.palette.solid) > 7.0, true);
        assert_eq!(l.text_primary.contrast(l.palette.solid) > 7.0, true);
        assert!(d.border_focus.contrast(d.palette.solid) >= d.focus_ring.min_contrast);
        assert!(l.border_focus.contrast(l.palette.solid) >= l.focus_ring.min_contrast);
        assert_eq!((d.radius_sm, d.radius_md, d.radius_lg), (8.0, 12.0, 16.0));
        assert_eq!((d.space_xs, d.space_sm, d.space_md, d.space_lg), (4.0, 8.0, 12.0, 16.0));
        assert_eq!((d.font_sm, d.font_md, d.font_lg, d.font_title), (11.5, 13.0, 15.0, 20.0));
    }

    #[test]
    fn high_contrast_tokens_keep_opaque_surfaces_and_strong_contrast() {
        for theme in [Theme::Dark, Theme::Light] {
            let look = Look { theme, ..Look::default() };
            let hc = DesignTokens::for_look(&look, true, false, 1.0);
            assert!(hc.high_contrast);
            assert_eq!(hc.surface_base.a, 1.0);
            assert_eq!(hc.surface_overlay.a, 1.0);
            assert_eq!(hc.border_width, 2.0);
            assert!(hc.text_primary.contrast(hc.surface_base) >= 7.0);
            assert!(hc.border_focus.contrast(hc.surface_base) >= 7.0);
            assert!(hc.disabled.contrast(hc.surface_base) >= 7.0);
            assert!(hc.on_accent.contrast(hc.accent) >= 7.0);
        }
    }

    #[test]
    fn reduced_motion_collapses_all_motion_tokens_to_zero() {
        let normal = DesignTokens::for_look(&Look::default(), false, false, 1.0);
        assert_eq!(
            normal.motion,
            MotionTokens { hover_ms: 100, tooltip_ms: 130, button_ms: 110, panel_ms: 180, complex_ms: 250 }
        );
        assert!((80..=300).contains(&normal.motion.hover_ms));
        assert!((80..=300).contains(&normal.motion.complex_ms));

        let reduced = DesignTokens::for_look(&Look::default(), false, true, 1.0);
        assert_eq!(reduced.motion, MotionTokens::ZERO);
        assert!(reduced.motion.hover().is_zero());
        assert!(reduced.motion.tooltip().is_zero());
        assert!(reduced.motion.button().is_zero());
        assert!(reduced.motion.panel().is_zero());
        assert!(reduced.motion.complex().is_zero());
    }

    #[test]
    fn dpi_scaling_handles_standard_and_invalid_factors() {
        assert_eq!(scaled_px(16.0, 1.0), 16.0);
        assert_eq!(scaled_px(16.0, 1.25), 20.0);
        assert_eq!(scaled_px(12.0, 1.5), 18.0);
        assert_eq!(scaled_px(13.0, 2.0), 26.0);
        assert_eq!(scaled_px(16.0, 0.0), 16.0);
        assert_eq!(scaled_px(16.0, f32::NAN), 16.0);
        let t = DesignTokens::for_look(&Look::default(), false, false, 1.5);
        assert_eq!(t.px(12.0), 18.0);
    }
}
