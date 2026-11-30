#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod boot;
pub mod catalog;
pub mod components;
pub mod dashboard;
pub mod error;
pub mod fatal;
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
pub use fatal::FatalSurface;
pub use ports::{
    Clock, DialogFuture, EnvironmentInfo, FileDialogs, FileMetadata, IdentifierSource, UiPorts,
};
pub use shell::Workspace;

use gpui_kit::{point, px, size, AppContext as _, Bounds, QuitMode, WindowBounds, WindowOptions};
use protocol::CoreHandle;

#[cfg(test)]
mod testing;

/// How the UI startup ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartupOutcome {
    /// The workspace window opened.
    Started,
    /// No usable window opened; the shell can exit while it still has a clean
    /// process state.
    Fatal { code: String, kind: types::ErrorKind },
}

/// Runs the UI and reports the startup outcome to `outcome`.
///
/// The callback runs once, before the event loop returns. It is `Fn` so a
/// caller can record the outcome in shared state and read it after `run`
/// returns, then set the process exit status.
pub fn run_with_outcome<F>(core: CoreHandle, ports: UiPorts, outcome: F)
where
    F: Fn(StartupOutcome) + 'static,
{
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut gpui_kit::App| {
            gpui_kit::init(cx);
            let missing = fonts::install(cx);
            if !missing.is_empty() {
                eprintln!("unifs: missing bundled font families: {missing:?}");
            }
            theme::apply(cx);
            match gpui_kit::open_window(window_options(), cx, move |window, cx| {
                cx.new(|cx| Workspace::new(core, ports, window, cx))
            }) {
                Ok(_) => outcome(StartupOutcome::Started),
                Err(error) => {
                    eprintln!("unifs: the main window could not be created ({error:#})");
                    let kind = types::ErrorKind::Bug;
                    outcome(StartupOutcome::Fatal { code: fatal::WINDOW_CODE.to_owned(), kind });
                    let detail = fatal::detail_for(fatal::WINDOW_CODE, kind);
                    match gpui_kit::open_window(fatal_window_options(), cx, move |_, cx| {
                        cx.new(|_| FatalSurface::new(detail))
                    }) {
                        Ok(_) => {}
                        Err(error) => {
                            eprintln!("unifs: the fatal window could not be created ({error:#})");
                            cx.quit();
                        }
                    }
                }
            }
        });
}

pub fn run(core: CoreHandle, ports: UiPorts) {
    run_with_outcome(core, ports, |_| {});
}

pub fn window_options() -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(1280.), px(800.)),
        ))),
        window_min_size: Some(size(px(1024.), px(700.))),
        ..gpui_kit::component::TitleBar::window_options()
    }
}

/// The smaller window used when the workspace window cannot open.
#[must_use]
pub fn fatal_window_options() -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(720.), px(360.)),
        ))),
        window_min_size: Some(size(px(480.), px(240.))),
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
