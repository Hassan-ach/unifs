use nsh_core::element::View;
use nsh_core::prelude::*;

use crate::services::transport::Endpoint;
use crate::state::AppState;
use crate::ui::{button as ui_button, error_banner, input, ButtonSize, ButtonVariant};

pub struct ConnectionDialogProps {
    pub state: AppState,
}

pub fn connection_dialog(props: ConnectionDialogProps) -> View {
    let state = props.state.clone();

    let default_path = ipc_default_socket_path();
    let socket_path = signal(default_path.to_string_lossy().to_string());
    let connection_error = state.error();

    let connect = {
        let state = state.clone();
        move || {
            let path = socket_path.get();
            state.clear_error();
            state.connect_to_endpoint(Endpoint::Unix(std::path::PathBuf::from(path)));
        }
    };

    view()
        .flex_col()
        .gap_4()
        .w(px(360.0))
        .p_6()
        .bg(move || nsh_base::theme().card)
        .rounded(move || nsh_base::theme().radius)
        .border_1()
        .border_color(move || nsh_base::theme().border)
        .child(
            text("Daemon socket path")
                .text_sm()
                .text_color(move || nsh_base::theme().muted_foreground),
        )
        .child(input(input::InputProps {
            placeholder: default_path.to_string_lossy().to_string(),
            value: socket_path,
            masked: false,
        }))
        .when_some(connection_error.get(), |this, message| {
            this.child(error_banner(message))
        })
        .child(ui_button(
            ButtonVariant::Primary,
            ButtonSize::Medium,
            false,
            connect,
            text("Connect"),
        ))
}

fn ipc_default_socket_path() -> std::path::PathBuf {
    ipc::default_socket_path()
}