use super::*;

#[test]
fn spacing_scales_with_rem() {
    let at_16 = LayoutTokens::default();
    let at_18 = LayoutTokens { rem: 18.0, ..LayoutTokens::default() };
    assert_eq!(at_16.space(4), 16.0);
    assert_eq!(at_18.space(4), 18.0);
    assert_eq!(at_18.space(2), 9.0);
}

#[test]
fn the_default_layout_shows_every_shell_region() {
    let spec = LayoutSpec::default();
    assert!(spec.title_bar);
    assert!(spec.sidebar);
    assert!(spec.status_bar);
}

#[test]
fn the_default_window_sizes_fit_the_shell_at_both_rem_values() {
    for rem in [16.0, 18.0] {
        let tokens = LayoutTokens { rem, ..LayoutTokens::default() };
        assert!(tokens.can_show_detail(1024.0 - tokens.sidebar_rem * rem));
        assert!(tokens.can_show_detail(1280.0 - tokens.sidebar_rem * rem));
    }
}

#[test]
fn pane_minimums_scale_and_gate_detail() {
    let tokens = LayoutTokens::default();
    assert_eq!(tokens.content_min(), 384.0);
    assert_eq!(tokens.detail_min(), 256.0);
    assert!(!tokens.can_show_detail(639.0));
    assert!(tokens.can_show_detail(640.0));
}
