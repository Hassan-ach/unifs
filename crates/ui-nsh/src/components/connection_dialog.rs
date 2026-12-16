//! `ConnectionDialog`: shown when the client is not connected to the daemon.
//! Collects the endpoint (Unix socket path) and daemon token, then connects.

use nsh_core::element::View;
use nsh_core::prelude::*;

use crate::services::transport::Endpoint;
use crate::state::AppState;
use crate::ui::{button as ui_button, input, ButtonSize, ButtonVariant};

/// Props for [`connection_dialog`].
pub struct ConnectionDialogProps {
    pub state: AppState,
}

/// A connection dialog for establishing the daemon connection.
pub fn connection_dialog(props: ConnectionDialogProps) -> View {
    let state = props.state.clone();

    let default_path = ipc_default_socket_path();
    let endpoint = signal(default_path.clone());
    let token = signal(String::new());
    let error = signal(None::<String>);

    let connect_with_credentials = move || {
        let e = endpoint.get();
        let t = token.get();
        error.set(None);
        state
            .connect_with_credentials(Endpoint::Unix(e), if t.is_empty() { None } else { Some(t) });
    };

    view()
        .flex_1()
        .flex_col()
        .items_center()
        .justify_center()
        .bg(move || nsh_base::theme().background)
        .text_color(move || nsh_base::theme().foreground)
        .child(
            view()
                .flex_col()
                .gap_4()
                .w(px(320.0))
                .p_6()
                .bg(move || nsh_base::theme().card)
                .rounded(move || nsh_base::theme().radius)
                .border_1()
                .border_color(move || nsh_base::theme().border)
                .child(text("Connect to Unifs").text_lg().font_weight(FontWeight::SEMIBOLD))
                .child(
                    text("Daemon socket path")
                        .text_sm()
                        .text_color(move || nsh_base::theme().muted_foreground),
                )
                .child(input(input::InputProps {
                    placeholder: default_path.to_string_lossy().to_string(),
                    value: endpoint.get().to_string_lossy().to_string(),
                    on_change: Box::new(move |v: String| endpoint.set(std::path::PathBuf::from(v))),
                    masked: false,
                }))
                .child(
                    text("Daemon auth token")
                        .text_sm()
                        .text_color(move || nsh_base::theme().muted_foreground),
                )
                .child(input(input::InputProps {
                    placeholder: "Enter token".to_owned(),
                    value: token.get(),
                    on_change: Box::new(move |v: String| token.set(v)),
                    masked: true,
                }))
                .when_some(error.get(), |this, message| {
                    this.child(
                        view()
                            .p_3()
                            .rounded(move || nsh_base::theme().radius)
                            .bg(move || nsh_base::theme().destructive.opacity(0.1))
                            .border_1()
                            .border_color(move || nsh_base::theme().destructive.opacity(0.5))
                            .child(
                                text(message)
                                    .text_sm()
                                    .text_color(move || nsh_base::theme().destructive),
                            ),
                    )
                })
                .child(ui_button(
                    ButtonVariant::Primary,
                    ButtonSize::Medium,
                    false,
                    connect_with_credentials,
                    text("Connect"),
                )),
        )
}

fn ipc_default_socket_path() -> std::path::PathBuf {
    ipc::default_socket_path()
}
