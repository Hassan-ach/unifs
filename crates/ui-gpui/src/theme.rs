//! Terrazzo semantic tokens and their application to gpui-kit.
//!
//! The palette constants come from `design/terrazzo-tokens.css`. They are
//! validated by contrast tests before any UI relies on them.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, Hsla};

/// The warning foreground/background pair for one appearance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WarningPair {
    pub foreground: u32,
    pub background: u32,
}

pub const LIGHT_WARNING: WarningPair =
    WarningPair { foreground: 0xA3_3A_17, background: 0xF6_DB_CF };

pub const DARK_WARNING: WarningPair =
    WarningPair { foreground: 0xEF_8A_66, background: 0x4A_24_1A };

fn relative_luminance(color: Hsla) -> f32 {
    let hsla_to_rgb = |color: Hsla| -> (f32, f32, f32) {
        let c = (1.0 - (2.0 * color.l - 1.0).abs()) * color.s;
        let x = c * (1.0 - ((color.h * 6.0) % 2.0 - 1.0).abs());
        let m = color.l - c / 2.0;
        let sector = (color.h * 6.0) as u32 % 6;
        let (r, g, b) = match sector {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        (r + m, g + m, b + m)
    };
    let (r, g, b) = hsla_to_rgb(color);
    let channel = |value: f32| {
        if value <= 0.039_28 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.212_6 * channel(r) + 0.715_2 * channel(g) + 0.072_2 * channel(b)
}

/// WCAG contrast ratio of two colors, in the range 1.0..=21.0.
pub fn contrast_ratio(foreground: Hsla, background: Hsla) -> f32 {
    let lighter = relative_luminance(foreground).max(relative_luminance(background));
    let darker = relative_luminance(foreground).min(relative_luminance(background));
    (lighter + 0.05) / (darker + 0.05)
}

fn hsla(rgb: u32) -> Hsla {
    Hsla::from(gpui_kit::rgb(rgb))
}

/// Apply the semantic tokens owned by this module to the kit theme.
pub fn apply(cx: &mut App) {
    Theme::update(cx, |theme| {
        let warning = match theme.mode {
            ThemeMode::Light => LIGHT_WARNING,
            ThemeMode::Dark => DARK_WARNING,
        };
        theme.colors.warning = hsla(warning.background);
        theme.colors.warning_foreground = hsla(warning.foreground);
        theme.font_family = crate::fonts::ONEST.into();
        theme.mono_font_family = crate::fonts::JETBRAINS_MONO.into();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warning_pairs_meet_the_accessibility_floor() {
        for pair in [LIGHT_WARNING, DARK_WARNING] {
            let ratio = contrast_ratio(hsla(pair.foreground), hsla(pair.background));
            assert!(ratio >= 4.5, "warning pair {pair:?} has ratio {ratio}");
        }
    }

    #[test]
    fn warning_pairs_match_the_design_targets() {
        let light = contrast_ratio(hsla(LIGHT_WARNING.foreground), hsla(LIGHT_WARNING.background));
        let dark = contrast_ratio(hsla(DARK_WARNING.foreground), hsla(DARK_WARNING.background));
        assert!((light - 5.02).abs() < 0.02, "light warning ratio {light}");
        assert!((dark - 5.45).abs() < 0.02, "dark warning ratio {dark}");
    }
}
