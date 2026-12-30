//! Unified design and motion tokens for the Island UI.
//!
//! Mirrors `goat_core::looks::{DesignTokens, MotionTokens}` without adding a
//! dependency on `goat-core`, keeping `goat-island` self-contained.

use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};

use crate::config::{Backdrop, Rgba, Theme};

/// Canonical UI motion durations (`80..=300` ms when enabled, `0` when reduced motion is active).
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
        if reduced_motion { Self::ZERO } else { Self::STANDARD }
    }
}

/// Time-based, interruptible scalar transition over `80..=300` ms (or instant when `duration_ms == 0`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TimedValue {
    value: f32,
    start: f32,
    target: f32,
    elapsed_ms: f32,
    duration_ms: u32,
}

impl TimedValue {
    pub fn retarget(&mut self, target: f32, duration_ms: u32) {
        if duration_ms == 0 {
            self.value = target;
            self.start = target;
            self.target = target;
            self.elapsed_ms = 0.0;
            self.duration_ms = 0;
            return;
        }
        if (self.target - target).abs() < 1e-5 && self.duration_ms > 0 {
            return;
        }
        self.start = self.value;
        self.target = target;
        self.elapsed_ms = 0.0;
        self.duration_ms = duration_ms.clamp(80, 300);
    }

    pub fn step(&mut self, dt_ms: f32) -> f32 {
        if self.duration_ms == 0 {
            self.value = self.target;
            return self.value;
        }
        self.elapsed_ms = (self.elapsed_ms + dt_ms.max(0.0)).min(self.duration_ms as f32);
        let t = (self.elapsed_ms / self.duration_ms as f32).clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        self.value = self.start + (self.target - self.start) * ease;
        if (t - 1.0).abs() < f32::EPSILON {
            self.value = self.target;
        }
        self.value
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn is_running(&self) -> bool {
        self.duration_ms > 0 && (self.value - self.target).abs() > 1e-4
    }
}

/// Design tokens derived from Island [`Theme`] and accessibility flags.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiTokens {
    pub dark: bool,
    pub high_contrast: bool,
    pub reduced_motion: bool,
    pub surface_base: Rgba,
    pub surface_raised: Rgba,
    pub border: Rgba,
    pub border_focus: Rgba,
    pub text_primary: Rgba,
    pub text_dim: Rgba,
    pub accent: Rgba,
    pub on_accent: Rgba,
    pub good: Rgba,
    pub warn: Rgba,
    pub bad: Rgba,
    pub disabled: Rgba,
    pub radius_sm: f32,
    pub radius_md: f32,
    pub radius_lg: f32,
    pub space_sm: f32,
    pub space_md: f32,
    pub focus_width: f32,
    pub motion: MotionTokens,
}

impl UiTokens {
    pub fn from_theme(theme: &Theme, high_contrast: bool, reduced_motion: bool) -> Self {
        let dark = luminance(theme.tint) < 0.45;
        let motion = MotionTokens::new(reduced_motion);
        if high_contrast {
            let hc = high_contrast_theme(dark);
            return Self {
                dark,
                high_contrast: true,
                reduced_motion,
                surface_base: hc.tint,
                surface_raised: if dark { Rgba(0x14, 0x14, 0x14, 0xFF) } else { Rgba(0xF2, 0xF2, 0xF2, 0xFF) },
                border: hc.text,
                border_focus: if dark { Rgba(0xFF, 0xFF, 0x00, 0xFF) } else { Rgba(0x00, 0x00, 0x80, 0xFF) },
                text_primary: hc.text,
                text_dim: hc.subtext,
                accent: hc.accent,
                on_accent: if dark { Rgba(0x00, 0x00, 0x00, 0xFF) } else { Rgba(0xFF, 0xFF, 0xFF, 0xFF) },
                good: if dark { Rgba(0x3F, 0xF2, 0x3F, 0xFF) } else { Rgba(0x00, 0x64, 0x00, 0xFF) },
                warn: if dark { Rgba(0xFF, 0xFF, 0x00, 0xFF) } else { Rgba(0x7C, 0x4A, 0x00, 0xFF) },
                bad: if dark { Rgba(0xFF, 0x6B, 0x6B, 0xFF) } else { Rgba(0xA8, 0x00, 0x00, 0xFF) },
                disabled: if dark { Rgba(0x9E, 0x9E, 0x9E, 0xFF) } else { Rgba(0x59, 0x59, 0x59, 0xFF) },
                radius_sm: 8.0,
                radius_md: 12.0,
                radius_lg: 16.0,
                space_sm: 8.0,
                space_md: 12.0,
                focus_width: 2.5,
                motion,
            };
        }

        let on_accent = if contrast_ratio(theme.accent, Rgba(0x10, 0x10, 0x14, 0xFF))
            >= contrast_ratio(theme.accent, Rgba(0xFF, 0xFF, 0xFF, 0xFF))
        {
            Rgba(0x10, 0x10, 0x14, 0xFF)
        } else {
            Rgba(0xFF, 0xFF, 0xFF, 0xFF)
        };
        let border = Rgba(theme.text.0, theme.text.1, theme.text.2, if dark { 0x18 } else { 0x14 });
        let border_focus = if contrast_ratio(theme.accent, theme.tint) >= 3.0 { theme.accent } else { theme.text };
        Self {
            dark,
            high_contrast: false,
            reduced_motion,
            surface_base: Rgba(theme.text.0, theme.text.1, theme.text.2, if dark { 0x12 } else { 0x1A }),
            surface_raised: Rgba(theme.text.0, theme.text.1, theme.text.2, if dark { 0x26 } else { 0x33 }),
            border,
            border_focus,
            text_primary: theme.text,
            text_dim: theme.subtext,
            accent: theme.accent,
            on_accent,
            good: if dark { Rgba(0x4A, 0xDE, 0x80, 0xFF) } else { Rgba(0x16, 0xA3, 0x4A, 0xFF) },
            warn: if dark { Rgba(0xFB, 0xBF, 0x24, 0xFF) } else { Rgba(0xB4, 0x53, 0x09, 0xFF) },
            bad: if dark { Rgba(0xF8, 0x71, 0x71, 0xFF) } else { Rgba(0xDC, 0x26, 0x26, 0xFF) },
            disabled: Rgba(theme.text.0, theme.text.1, theme.text.2, 0x59),
            radius_sm: 8.0,
            radius_md: 12.0,
            radius_lg: 16.0,
            space_sm: 8.0,
            space_md: 12.0,
            focus_width: 2.0,
            motion,
        }
    }
}

/// Builds an opaque High Contrast [`Theme`] preserving >= 7:1 text contrast.
pub fn high_contrast_theme(dark: bool) -> Theme {
    if dark {
        Theme {
            backdrop: Backdrop::Solid,
            tint: Rgba(0x00, 0x00, 0x00, 0xFF),
            text: Rgba(0xFF, 0xFF, 0xFF, 0xFF),
            subtext: Rgba(0xE5, 0xE5, 0xE5, 0xFF),
            accent: Rgba(0x1A, 0xEB, 0xFF, 0xFF),
            chosen: true,
        }
    } else {
        Theme {
            backdrop: Backdrop::Solid,
            tint: Rgba(0xFF, 0xFF, 0xFF, 0xFF),
            text: Rgba(0x00, 0x00, 0x00, 0xFF),
            subtext: Rgba(0x1A, 0x1A, 0x1A, 0xFF),
            accent: Rgba(0x00, 0x00, 0x9F, 0xFF),
            chosen: true,
        }
    }
}

/// Whether Windows High Contrast mode is currently enabled.
pub fn is_high_contrast() -> bool {
    let mut hc = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some((&mut hc as *mut HIGHCONTRASTW).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_ok() && hc.dwFlags.contains(HCF_HIGHCONTRASTON)
}

fn luminance(c: Rgba) -> f32 {
    let chan = |u: u8| {
        let v = f32::from(u) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * chan(c.0) + 0.7152 * chan(c.1) + 0.0722 * chan(c.2)
}

pub fn contrast_ratio(a: Rgba, b: Rgba) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_tokens_match_spec_and_collapse_when_reduced() {
        let normal = MotionTokens::new(false);
        assert_eq!(normal.hover_ms, 100);
        assert_eq!(normal.tooltip_ms, 130);
        assert_eq!(normal.button_ms, 110);
        assert_eq!(normal.panel_ms, 180);
        assert_eq!(normal.complex_ms, 250);
        for d in [normal.hover_ms, normal.tooltip_ms, normal.button_ms, normal.panel_ms, normal.complex_ms] {
            assert!((80..=300).contains(&d));
        }

        assert_eq!(MotionTokens::new(true), MotionTokens::ZERO);
    }

    #[test]
    fn timed_value_is_interruptible_and_respects_reduced_motion() {
        let mut tv = TimedValue::default();
        tv.retarget(1.0, 100);
        assert!(tv.is_running());
        let mid = tv.step(50.0);
        assert!(mid > 0.0 && mid < 1.0);

        // Interrupting mid-flight starts from the current value without jumping.
        tv.retarget(0.0, 100);
        assert!((tv.value() - mid).abs() < 1e-5);
        assert_eq!(tv.step(100.0), 0.0);
        assert!(!tv.is_running());

        // Reduced motion snaps at once.
        tv.retarget(1.0, 0);
        assert_eq!(tv.value(), 1.0);
        assert!(!tv.is_running());
    }

    #[test]
    fn high_contrast_tokens_have_opaque_surfaces_and_strong_contrast() {
        for dark in [true, false] {
            let theme = high_contrast_theme(dark);
            let tokens = UiTokens::from_theme(&theme, true, false);
            assert!(tokens.high_contrast);
            assert_eq!(tokens.surface_base.3, 0xFF);
            assert!(contrast_ratio(tokens.text_primary, tokens.surface_base) >= 7.0);
            assert!(contrast_ratio(tokens.border_focus, tokens.surface_base) >= 7.0);
            assert!(contrast_ratio(tokens.on_accent, tokens.accent) >= 7.0);
            assert!(contrast_ratio(tokens.disabled, tokens.surface_base) >= 7.0);
        }
    }
}
