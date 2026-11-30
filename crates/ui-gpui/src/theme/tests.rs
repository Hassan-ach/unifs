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
