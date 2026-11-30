use super::*;

#[test]
fn changing_theme_mode_leaves_the_layout_profile_alone() {
    let mut state = UiState::new(ThemeMode::Light);
    assert!(state.set_layout_profile(LayoutProfile::Compact));
    assert!(state.set_theme_mode(ThemeMode::Dark));
    assert_eq!(state.theme_mode(), ThemeMode::Dark);
    assert_eq!(state.layout_profile(), LayoutProfile::Compact);
}

#[test]
fn the_destination_survives_a_theme_and_layout_change() {
    let mut state = UiState::new(ThemeMode::Light);
    assert!(state.set_destination(Destination::Security));
    assert!(state.set_theme_mode(ThemeMode::Dark));
    assert!(state.set_layout_profile(LayoutProfile::Compact));
    assert_eq!(state.destination(), Destination::Security);
}

#[test]
fn setting_the_same_value_reports_no_change() {
    let mut state = UiState::new(ThemeMode::Light);
    assert!(!state.set_theme_mode(ThemeMode::Light));
    assert!(!state.set_layout_profile(LayoutProfile::Comfortable));
}

#[gpui_kit::test]
fn applying_the_state_theme_updates_the_kit_theme(cx: &mut gpui_kit::TestAppContext) {
    let state = UiState::new(ThemeMode::Dark);
    cx.update(|cx| {
        gpui_kit::init(cx);
        state.apply_theme(cx);
    });
    cx.update(|cx| {
        assert_eq!(gpui_kit::component::Theme::global(cx).mode, ThemeMode::Dark);
    });
}
