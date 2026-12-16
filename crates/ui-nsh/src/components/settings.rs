use nsh_core::prelude::*;
use protocol::{Query, QueryResult};
use types::EncryptionMode;

use crate::services::protocol_ui::run_query;
use crate::state::AppState;
use crate::ui::error_banner;

pub struct SettingsProps {
    pub state: AppState,
}

pub fn settings(props: SettingsProps) -> impl IntoElement {
    let state = props.state.clone();
    let state_for_source = state.clone();
    let snapshot = resource(
        move || state_for_source.connection_status().get().is_connected().then_some(()),
        move |_, _| {
            let client = state.daemon_client();
            async move {
                run_query(&client, Query::GetSettings, |result| match result {
                    QueryResult::Settings(settings) => Ok(settings),
                    _ => Err("unexpected settings reply".to_owned()),
                })
                .await
            }
        },
    );

    view()
        .flex_1()
        .flex_col()
        .gap_3()
        .p_4()
        .child(text("Settings").text_lg().font_weight(FontWeight::SEMIBOLD))
        .child(
            view()
                .flex_col()
                .gap_2()
                .when_some(snapshot.get(), |this, settings| {
                    this.child(setting_row(
                        "Encryption default",
                        encryption_label(settings.encryption_default),
                    ))
                    .child(setting_row(
                        "Password at launch",
                        if settings.password_at_launch { "Yes" } else { "No" },
                    ))
                })
                .when_some(snapshot.error(), |this, message| this.child(error_banner(message)))
                .child(when(
                    move || snapshot.get().is_none() && snapshot.error().is_none(),
                    || {
                        text("Loading settings…")
                            .text_sm()
                            .text_color(move || nsh_base::theme().muted_foreground)
                    },
                )),
        )
}

fn setting_row(label: &'static str, value: &'static str) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .p_3()
        .rounded(move || nsh_base::theme().radius)
        .bg(move || nsh_base::theme().card)
        .border_1()
        .border_color(move || nsh_base::theme().border)
        .child(
            text(label)
                .text_sm()
                .text_color(move || nsh_base::theme().muted_foreground),
        )
        .child(text(value).text_sm().text_color(move || nsh_base::theme().foreground))
}

fn encryption_label(mode: EncryptionMode) -> &'static str {
    match mode {
        EncryptionMode::Encrypted => "Encrypted",
        EncryptionMode::Plain => "Plain",
    }
}