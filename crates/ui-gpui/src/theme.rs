//! Terrazzo semantic tokens and their application to gpui-kit.
//!
//! The palette constants come from `design/terrazzo-tokens.css`. They are
//! validated by contrast tests before any UI relies on them.

use gpui_kit::component::{Theme, ThemeColor, ThemeMode};
use gpui_kit::{px, App, Hsla};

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

/// The complete Terrazzo palette for one appearance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub canvas: u32,
    pub window: u32,
    pub sidebar: u32,
    pub surface2: u32,
    pub input: u32,
    pub foreground: u32,
    pub muted: u32,
    pub border: u32,
    pub border_strong: u32,
    pub control_border: u32,
    pub primary: u32,
    pub primary_hover: u32,
    pub primary_ink: u32,
    pub selection: u32,
    pub focus: u32,
    pub success: u32,
    pub success_bg: u32,
    pub warning: u32,
    pub warning_bg: u32,
    pub danger: u32,
    pub danger_bg: u32,
    pub info: u32,
    pub info_bg: u32,
    pub shadow: u32,
    pub overlay: u32,
    pub overlay_alpha: f32,
}

pub const LIGHT: Palette = Palette {
    canvas: 0xF5_F1_EB,
    window: 0xFE_FD_FB,
    sidebar: 0xE9_E4_DC,
    surface2: 0xE9_E4_DC,
    input: 0xFE_FD_FB,
    foreground: 0x0F_0D_0B,
    muted: 0x5C_57_53,
    border: 0xC5_C0_B8,
    border_strong: 0x75_70_68,
    control_border: 0x75_70_68,
    primary: 0x0F_0D_0B,
    primary_hover: 0x29_26_24,
    primary_ink: 0xF5_F1_EB,
    selection: 0xF6_DB_CF,
    focus: 0xAA_36_06,
    success: 0x31_5C_49,
    success_bg: 0xE4_EC_E6,
    warning: 0xA3_3A_17,
    warning_bg: 0xF6_DB_CF,
    danger: 0x8F_33_2B,
    danger_bg: 0xF3_DE_DA,
    info: 0x4A_48_42,
    info_bg: 0xE9_E4_DC,
    shadow: 0xDB_D5_CC,
    overlay: 0x0F_0D_0B,
    overlay_alpha: 0.60,
};

pub const DARK: Palette = Palette {
    canvas: 0x0B_09_07,
    window: 0x14_11_0F,
    sidebar: 0x10_0D_0B,
    surface2: 0x24_20_1C,
    input: 0x17_14_11,
    foreground: 0xF5_F1_EA,
    muted: 0xB8_B0_A6,
    border: 0x4A_44_3D,
    border_strong: 0x82_7A_70,
    control_border: 0x82_7A_70,
    primary: 0xF5_F1_EA,
    primary_hover: 0xE9_E4_DC,
    primary_ink: 0x0F_0D_0B,
    selection: 0x4A_24_1A,
    focus: 0xDF_77_52,
    success: 0x9F_C0_A8,
    success_bg: 0x1E_2C_23,
    warning: 0xEF_8A_66,
    warning_bg: 0x4A_24_1A,
    danger: 0xF1_A3_97,
    danger_bg: 0x3A_21_1E,
    info: 0xD8_D0_C5,
    info_bg: 0x2B_27_22,
    shadow: 0x0B_09_07,
    overlay: 0x00_00_00,
    overlay_alpha: 0.60,
};

impl Palette {
    #[must_use]
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => LIGHT,
            ThemeMode::Dark => DARK,
        }
    }

    /// Write every semantic role onto the kit color set.
    pub fn write(&self, colors: &mut ThemeColor) {
        colors.background = hsla(self.canvas);
        colors.foreground = hsla(self.foreground);

        colors.popover = hsla(self.window);
        colors.popover_foreground = hsla(self.foreground);

        colors.sidebar = hsla(self.sidebar);
        colors.sidebar_foreground = hsla(self.foreground);
        colors.sidebar_border = hsla(self.border);
        colors.sidebar_accent = hsla(self.surface2);
        colors.sidebar_accent_foreground = hsla(self.foreground);
        colors.sidebar_primary = hsla(self.primary);
        colors.sidebar_primary_foreground = hsla(self.primary_ink);

        colors.secondary = hsla(self.surface2);
        colors.secondary_foreground = hsla(self.foreground);
        colors.secondary_hover = hsla(self.surface2);
        colors.secondary_active = hsla(self.surface2);
        colors.muted = hsla(self.surface2);
        colors.muted_foreground = hsla(self.muted);
        colors.accent = hsla(self.selection);
        colors.accent_foreground = hsla(self.foreground);

        colors.primary = hsla(self.primary);
        colors.primary_foreground = hsla(self.primary_ink);
        colors.primary_hover = hsla(self.primary_hover);
        colors.primary_active = hsla(self.primary_hover);
        colors.selection = hsla(self.selection);
        colors.ring = hsla(self.focus);
        colors.caret = hsla(self.focus);
        colors.link = hsla(self.focus);
        colors.link_hover = hsla(self.focus);
        colors.link_active = hsla(self.focus);

        colors.success = hsla(self.success_bg);
        colors.success_foreground = hsla(self.success);
        colors.success_hover = hsla(self.success_bg);
        colors.success_active = hsla(self.success_bg);
        colors.warning = hsla(self.warning_bg);
        colors.warning_foreground = hsla(self.warning);
        colors.warning_hover = hsla(self.warning_bg);
        colors.warning_active = hsla(self.warning_bg);
        colors.danger = hsla(self.danger_bg);
        colors.danger_foreground = hsla(self.danger);
        colors.danger_hover = hsla(self.danger_bg);
        colors.danger_active = hsla(self.danger_bg);
        colors.info = hsla(self.info_bg);
        colors.info_foreground = hsla(self.info);
        colors.info_hover = hsla(self.info_bg);
        colors.info_active = hsla(self.info_bg);

        colors.border = hsla(self.border);
        colors.input = hsla(self.control_border);
        colors.window_border = hsla(self.border_strong);
        colors.overlay = hsla(self.overlay).alpha(self.overlay_alpha);

        colors.button = hsla(self.window);
        colors.button_foreground = hsla(self.foreground);
        colors.button_hover = hsla(self.surface2);
        colors.button_active = hsla(self.surface2);
        colors.button_primary = hsla(self.primary);
        colors.button_primary_foreground = hsla(self.primary_ink);
        colors.button_primary_hover = hsla(self.primary_hover);
        colors.button_primary_active = hsla(self.primary_hover);
        colors.button_secondary = hsla(self.surface2);
        colors.button_secondary_foreground = hsla(self.foreground);
        colors.button_secondary_hover = hsla(self.surface2);
        colors.button_secondary_active = hsla(self.surface2);
        colors.button_danger = hsla(self.danger_bg);
        colors.button_danger_foreground = hsla(self.danger);
        colors.button_danger_hover = hsla(self.danger_bg);
        colors.button_danger_active = hsla(self.danger_bg);
        colors.button_warning = hsla(self.warning_bg);
        colors.button_warning_foreground = hsla(self.warning);
        colors.button_warning_hover = hsla(self.warning_bg);
        colors.button_warning_active = hsla(self.warning_bg);
        colors.button_success = hsla(self.success_bg);
        colors.button_success_foreground = hsla(self.success);
        colors.button_success_hover = hsla(self.success_bg);
        colors.button_success_active = hsla(self.success_bg);
        colors.button_info = hsla(self.info_bg);
        colors.button_info_foreground = hsla(self.info);
        colors.button_info_hover = hsla(self.info_bg);
        colors.button_info_active = hsla(self.info_bg);

        colors.list = hsla(self.window);
        colors.list_even = hsla(self.window);
        colors.list_hover = hsla(self.surface2);
        colors.list_active = hsla(self.selection);
        colors.list_active_border = hsla(self.focus);
        colors.list_head = hsla(self.surface2);
        colors.list_highlight_foreground = hsla(self.foreground);

        colors.table = hsla(self.window);
        colors.table_even = hsla(self.window);
        colors.table_hover = hsla(self.surface2);
        colors.table_active = hsla(self.selection);
        colors.table_active_border = hsla(self.focus);
        colors.table_head = hsla(self.surface2);
        colors.table_head_foreground = hsla(self.muted);
        colors.table_row_border = hsla(self.border);
        colors.table_foot = hsla(self.surface2);
        colors.table_foot_foreground = hsla(self.muted);

        colors.tab = hsla(self.window);
        colors.tab_active = hsla(self.surface2);
        colors.tab_active_foreground = hsla(self.foreground);
        colors.tab_bar = hsla(self.sidebar);
        colors.tab_bar_segmented = hsla(self.surface2);
        colors.tab_foreground = hsla(self.muted);

        colors.title_bar = hsla(self.sidebar);
        colors.title_bar_border = hsla(self.border);
        colors.status_bar = hsla(self.primary);
        colors.status_bar_border = hsla(self.border);

        colors.scrollbar = hsla(self.window);
        colors.scrollbar_thumb = hsla(self.border);
        colors.scrollbar_thumb_hover = hsla(self.border_strong);
        colors.skeleton = hsla(self.surface2);
        colors.switch = hsla(self.control_border);
        colors.switch_thumb = hsla(self.window);
        colors.progress_bar = hsla(self.primary);
        colors.accordion = hsla(self.window);
        colors.group_box = hsla(self.window);
        colors.group_box_foreground = hsla(self.foreground);
        colors.description_list_label = hsla(self.surface2);
        colors.description_list_label_foreground = hsla(self.muted);
        colors.drop_target = hsla(self.selection);
        colors.drag_border = hsla(self.focus);
        colors.slider_bar = hsla(self.surface2);
        colors.slider_thumb = hsla(self.primary);
    }
}

/// Product tokens the kit theme has no field for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerrazzoThemeTokens {
    pub palette: Palette,
    pub hard_offset: f32,
    pub display_font: &'static str,
    pub body_font: &'static str,
    pub mono_font: &'static str,
}

impl TerrazzoThemeTokens {
    pub const LIGHT: Self = Self {
        palette: LIGHT,
        hard_offset: 14.0,
        display_font: crate::fonts::SYNE,
        body_font: crate::fonts::ONEST,
        mono_font: crate::fonts::JETBRAINS_MONO,
    };

    pub const DARK: Self = Self { palette: DARK, ..Self::LIGHT };

    #[must_use]
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self::LIGHT,
            ThemeMode::Dark => Self::DARK,
        }
    }
}

/// Applies one palette to the kit theme.
pub struct ThemeController;

impl ThemeController {
    /// Switch mode first, then write the palette: a mode change reloads the
    /// registered kit theme over edits made in the same closure.
    pub fn apply(cx: &mut App, mode: ThemeMode) {
        Theme::update(cx, |theme| {
            theme.mode = mode;
        });
        let palette = Palette::for_mode(mode);
        Theme::update(cx, |theme| {
            palette.write(&mut theme.colors);
            theme.radius = px(0.);
            theme.radius_lg = px(0.);
            theme.window_radius = px(0.);
            theme.shadow = false;
            theme.font_family = crate::fonts::ONEST.into();
            theme.mono_font_family = crate::fonts::JETBRAINS_MONO.into();
        });
    }
}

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

/// Convert a packed RGB value to an `Hsla`.
#[must_use]
pub fn hsla(rgb: u32) -> Hsla {
    Hsla::from(gpui_kit::rgb(rgb))
}

/// The active palette for the current theme mode.
#[must_use]
pub fn palette(cx: &App) -> Palette {
    Palette::for_mode(Theme::global(cx).mode)
}

/// Hairline or strong rule color for the active palette.
#[must_use]
pub fn rule_color(cx: &App, strong: bool) -> Hsla {
    let palette = palette(cx);
    if strong {
        hsla(palette.border_strong)
    } else {
        hsla(palette.border)
    }
}

/// Danger text color for the active palette.
#[must_use]
pub fn danger_text(cx: &App) -> Hsla {
    hsla(palette(cx).danger)
}

/// Apply the palette for the current mode.
pub fn apply(cx: &mut App) {
    let mode = Theme::global(cx).mode;
    ThemeController::apply(cx, mode);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hsla_color(rgb: u32) -> Hsla {
        hsla(rgb)
    }

    #[test]
    fn warning_pairs_meet_the_accessibility_floor() {
        for pair in [LIGHT_WARNING, DARK_WARNING] {
            let ratio = contrast_ratio(hsla(pair.foreground), hsla(pair.background));
            assert!(ratio >= 4.5, "warning pair {pair:?} has ratio {ratio}");
        }
    }

    #[test]
    fn enabled_control_boundaries_meet_the_non_text_floor() {
        for palette in [LIGHT, DARK] {
            for surface in [palette.canvas, palette.window, palette.sidebar] {
                let ratio = contrast_ratio(hsla(palette.control_border), hsla(surface));
                assert!(ratio >= 3.0, "control border on {surface:06X} has ratio {ratio}");
            }
        }
    }

    #[test]
    fn text_and_status_pairs_meet_the_text_floor() {
        for palette in [LIGHT, DARK] {
            let pairs = [
                (palette.foreground, palette.canvas, "body on canvas"),
                (palette.foreground, palette.window, "body on window"),
                (palette.muted, palette.window, "muted on window"),
                (palette.muted, palette.sidebar, "muted on sidebar"),
                (palette.primary_ink, palette.primary, "ink on primary"),
                (palette.warning, palette.warning_bg, "warning"),
                (palette.success, palette.success_bg, "success"),
                (palette.danger, palette.danger_bg, "danger"),
                (palette.info, palette.info_bg, "info"),
            ];
            for (front, back, name) in pairs {
                let ratio = contrast_ratio(hsla(front), hsla(back));
                assert!(ratio >= 4.5, "{name} has ratio {ratio}");
            }
        }
    }

    #[gpui_kit::test]
    fn applying_the_palette_sets_every_semantic_role(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            ThemeController::apply(cx, ThemeMode::Light);
        });
        cx.update(|cx| {
            let theme = Theme::global(cx);
            assert_eq!(theme.mode, ThemeMode::Light);
            assert_eq!(hsla_color(LIGHT.canvas), theme.background);
            assert_eq!(hsla_color(LIGHT.window), theme.popover);
            assert_eq!(hsla_color(LIGHT.sidebar), theme.sidebar);
            assert_eq!(hsla_color(LIGHT.foreground), theme.foreground);
            assert_eq!(hsla_color(LIGHT.muted), theme.muted_foreground);
            assert_eq!(hsla_color(LIGHT.primary), theme.primary);
            assert_eq!(hsla_color(LIGHT.primary_ink), theme.primary_foreground);
            assert_eq!(hsla_color(LIGHT.selection), theme.selection);
            assert_eq!(hsla_color(LIGHT.focus), theme.ring);
            assert_eq!(hsla_color(LIGHT.border), theme.border);
            assert_eq!(hsla_color(LIGHT.control_border), theme.input);
            assert_eq!(hsla_color(LIGHT.warning), theme.warning_foreground);
            assert_eq!(hsla_color(LIGHT.warning_bg), theme.warning);
            assert_eq!(theme.radius, gpui_kit::px(0.));
            assert_eq!(theme.radius_lg, gpui_kit::px(0.));
            assert_eq!(theme.font_family, crate::fonts::ONEST);
            assert_eq!(theme.mono_font_family, crate::fonts::JETBRAINS_MONO);
            assert!(theme.focus_ring);
        });
    }

    #[gpui_kit::test]
    fn switching_modes_replaces_the_previous_palette(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            ThemeController::apply(cx, ThemeMode::Light);
            ThemeController::apply(cx, ThemeMode::Dark);
        });
        cx.update(|cx| {
            let theme = Theme::global(cx);
            assert_eq!(theme.mode, ThemeMode::Dark);
            assert_eq!(hsla_color(DARK.canvas), theme.background);
            assert_eq!(hsla_color(DARK.window), theme.popover);
            assert_eq!(hsla_color(DARK.warning_bg), theme.warning);
            assert_ne!(theme.background, hsla_color(LIGHT.canvas));
        });
    }

    #[test]
    fn warning_pairs_match_the_design_targets() {
        let light = contrast_ratio(hsla(LIGHT_WARNING.foreground), hsla(LIGHT_WARNING.background));
        let dark = contrast_ratio(hsla(DARK_WARNING.foreground), hsla(DARK_WARNING.background));
        assert!((light - 5.02).abs() < 0.02, "light warning ratio {light}");
        assert!((dark - 5.45).abs() < 0.02, "dark warning ratio {dark}");
    }
}
