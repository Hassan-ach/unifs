use nsh_core::prelude::*;
use protocol::{AccountSummary, Command, Query, QueryResult, RequestEvent};
use types::ProviderId;

use crate::services::protocol_ui::{await_terminal_command, run_query, user_facing_error};
use crate::state::AppState;
use crate::ui::{button as ui_button, error_banner, ButtonSize, ButtonVariant};

pub struct AccountsProps {
    pub state: AppState,
}

pub fn accounts(props: AccountsProps) -> impl IntoElement {
    let state = props.state.clone();
    let local_error = signal(None::<String>);
    let busy = signal(false);
    let account_list = signal(None::<Vec<AccountSummary>>);
    let load_error = signal(None::<String>);
    let loading = signal(false);

    let state_loader = state.clone();
    effect(move || {
        let connected = state_loader.connection_status().get().is_connected();
        let epoch = state_loader.session_epoch().get();
        if !connected {
            account_list.set(None);
            return;
        }
        let _ = epoch;
        let client = state_loader.daemon_client();
        let account_list = account_list;
        let load_error = load_error;
        let loading = loading;
        loading.set(true);
        spawn(async move {
            match run_query(&client, Query::ListAccounts, |result| match result {
                QueryResult::Accounts(accounts) => Ok(accounts.accounts),
                _ => Err("unexpected accounts reply".to_owned()),
            })
            .await
            {
                Ok(accounts) => {
                    account_list.set(Some(accounts));
                    load_error.set(None);
                }
                Err(message) => load_error.set(Some(message)),
            }
            loading.set(false);
        });
    });

    let connect_provider = {
        let local_error = local_error;
        let busy = busy;
        move |state: AppState, provider: ProviderId| {
            let client = state.daemon_client();
            local_error.set(None);
            busy.set(true);
            spawn(async move {
                let result = match client.submit_command(Command::ConnectAccount {
                    provider,
                    reconnect_account_id: None,
                }) {
                    Ok(handle) => await_terminal_command(&handle).await,
                    Err(e) => {
                        busy.set(false);
                        local_error.set(Some(format!("cannot connect account: {e}")));
                        return;
                    }
                };
                busy.set(false);
                match result {
                    Ok(RequestEvent::Completed(_)) => state.bump_session(),
                    Ok(RequestEvent::Failed(error)) => {
                        local_error.set(Some(user_facing_error(&error)));
                    }
                    Ok(_) => local_error.set(Some("Unexpected connect-account response".to_owned())),
                    Err(message) => local_error.set(Some(message)),
                }
            });
        }
    };

    view()
        .flex_1()
        .flex_col()
        .gap_3()
        .p_4()
        .child(text("Accounts").text_lg().font_weight(FontWeight::SEMIBOLD))
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(ui_button(
                    ButtonVariant::Primary,
                    ButtonSize::Medium,
                    busy.get(),
                    {
                        let state = state.clone();
                        move || connect_provider(state.clone(), ProviderId::Local)
                    },
                    text("Connect local"),
                ))
                .child(ui_button(
                    ButtonVariant::Secondary,
                    ButtonSize::Medium,
                    busy.get(),
                    {
                        let state = state.clone();
                        move || connect_provider(state.clone(), ProviderId::Gdrive)
                    },
                    text("Connect Google Drive"),
                )),
        )
        .when_some(local_error.get(), |this, message| this.child(error_banner(message)))
        .when_some(load_error.get(), |this, message| this.child(error_banner(message)))
        .child(when(
            move || loading.get(),
            || {
                text("Loading accounts…")
                    .text_sm()
                    .text_color(move || nsh_base::theme().muted_foreground)
            },
        ))
        .child(
            view().flex_1().flex_col().gap_2().when_some(account_list.get(), |this, accounts| {
                if accounts.is_empty() {
                    this.child(
                        text("No connected accounts")
                            .text_sm()
                            .text_color(move || nsh_base::theme().muted_foreground),
                    )
                } else {
                    let mut section = this;
                    for account in accounts {
                        section = section.child(account_row(account));
                    }
                    section
                }
            }),
        )
}

fn provider_label(provider: ProviderId) -> &'static str {
    match provider {
        ProviderId::Local => "local",
        ProviderId::Gdrive => "Google Drive",
    }
}

fn account_row(summary: AccountSummary) -> impl IntoElement {
    view()
        .flex_col()
        .gap_1()
        .p_3()
        .rounded(move || nsh_base::theme().radius)
        .bg(move || nsh_base::theme().card)
        .border_1()
        .border_color(move || nsh_base::theme().border)
        .child(
            text(summary.display_identifier.clone())
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            text(format!(
                "{} · {:?}",
                provider_label(summary.provider),
                summary.status
            ))
                .text_xs()
                .text_color(move || nsh_base::theme().muted_foreground),
        )
}