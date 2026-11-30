use super::*;

#[test]
fn window_defaults_match_the_design_contract() {
    let options = window_options();
    let WindowBounds::Windowed(bounds) = options.window_bounds.expect("window bounds") else {
        panic!("expected windowed bounds")
    };
    assert_eq!(bounds.size, size(px(1280.), px(800.)));
    assert_eq!(options.window_min_size, Some(size(px(1024.), px(700.))));
}
