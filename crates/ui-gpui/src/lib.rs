#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod boot;
pub mod catalog;
pub mod dashboard;
pub mod error;
pub mod files;
pub mod fonts;
pub mod layout;
pub mod onboarding;
pub mod ports;
pub mod recovery_keys;
pub mod shell;
pub mod state;
pub mod theme;
pub mod unlock;

pub use error::Error;
pub use ports::{Clock, DialogFuture, EnvironmentInfo, FileDialogs, IdentifierSource, UiPorts};
pub use shell::Workspace;

use gpui_kit::{point, px, size, AppContext as _, Bounds, WindowBounds, WindowOptions};
use protocol::CoreHandle;

#[cfg(test)]
mod testing;

pub fn run(core: CoreHandle, ports: UiPorts) {
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(
        move |cx: &mut gpui_kit::App| {
            gpui_kit::init(cx);
            let missing = fonts::install(cx);
            if !missing.is_empty() {
                eprintln!("unifs: missing bundled font families: {missing:?}");
            }
            theme::apply(cx);
            let _ = gpui_kit::open_window(window_options(), cx, move |window, cx| {
                cx.new(|cx| Workspace::new(core, ports, window, cx))
            });
        },
    );
}

pub fn window_options() -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(1280.), px(800.)),
        ))),
        window_min_size: Some(size(px(1024.), px(700.))),
        ..Default::default()
    }
}

#[cfg(test)]
mod window_tests {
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
}
