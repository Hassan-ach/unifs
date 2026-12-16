mod app;
mod components;
pub mod logging;
mod services;
mod state;

use nsh_base::theme;
use nsh_core::element::desktop::window as app_window;
use nsh_core::prelude::*;
use tracing::info;

use crate::app::app_shell;
use crate::state::AppState;

#[native_module("ui-nsh/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

#[component]
pub fn App() -> impl IntoElement {
    let state = AppState::new();
    let client = state.daemon_client();

    let connect_state = state.clone();
    let connect_client = client.clone();
    effect(move || {
        let state = connect_state.clone();
        let client = connect_client.clone();
        spawn(async move {
            state.set_connecting();
            match client.connect().await {
                Ok(()) => state.set_connected(),
                Err(e) => state.set_failed(e.to_string()),
            }
        });
    });

    let events_client = state.daemon_client();
    let events_state = state.clone();
    effect(move || {
        let client = events_client.clone();
        let events = events_state.events();
        set_interval(std::time::Duration::from_millis(200), move || {
            match client.try_next_event() {
                Ok(Some(event)) => {
                    events.update(|list| {
                        list.push(event);
                        if list.len() > 50 {
                            list.remove(0);
                        }
                    });
                }
                Ok(None) => {}
                Err(_) => {}
            }
        });
    });

    app_window().id("main").content(move || {
        info!("rendering the main window");
        view()
            .flex_1()
            .bg(move || theme().background)
            .text_color(move || theme().foreground)
            .child(app_shell(state.clone()))
    })
}
