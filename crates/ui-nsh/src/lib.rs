mod app;
mod components;
pub mod logging;
pub mod services;
pub mod state;
mod ui;

pub use ui::theme::compiled_tokens;

use nsh_core::element::desktop::window as app_window;
use nsh_core::prelude::*;
use tracing::debug;

use crate::app::app_shell;
use crate::state::AppState;
use crate::ui::theme;

#[native_module("ui-nsh/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>().tokens_from(theme::tokens);
}

#[component]
pub fn App() -> impl IntoElement {
    let state = AppState::new();

    let connect_state = state.clone();
    effect(move || connect_state.connect());

    let events_state = state.clone();
    effect(move || events_state.poll_events());

    let session_state = state.clone();
    effect(move || {
        let status = session_state.connection_status().get();
        let _epoch = session_state.session_epoch().get();
        if status.is_connected() {
            session_state.refresh_session();
        } else {
            session_state.clear_session();
        }
    });

    app_window().id("main").content(move || {
        debug!("rendering the main window");
        view()
            .flex_1()
            .bg(move || theme::theme().background)
            .text_color(move || theme::theme().foreground)
            .child(app_shell(state.clone()))
    })
}
