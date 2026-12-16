use std::collections::HashMap;

use nsh_core::prelude::*;
use protocol::{AccountSummary, AccountUsage, Command, Query, QueryResult, RequestEvent};
use types::{AccountId, AccountRole, ProviderId};

use crate::services::protocol_ui::{await_terminal_command, run_query, user_facing_error};
use crate::state::AppState;
use crate::ui::{account_card, button as ui_button, error_banner, section, AccountCardProps, ButtonSize, ButtonVariant};

pub struct AccountsProps {
    pub state: AppState,
}

pub fn accounts(props: AccountsProps) -> impl IntoElement {
    let state = props.state.clone();
    let local_error = signal(None::<String>);
    let busy = signal(false);
    let account_list = signal(None::<Vec<AccountSummary>>);
    let usage_by_account = signal(HashMap::<AccountId, AccountUsage>::new());
    let load_error = signal(None::<String>);
    let loading = signal(false);

    let state_loader = state.clone();
    effect(move || {
        let connected = state_loader.connection_status().get().is_connected();
        let epoch = state_loader.session_epoch().get();
        if !connected {
            account_list.set(None);
            usage_by_account.set(HashMap::new());
            return;
        }
        let _ = epoch;
        let client = state_loader.daemon_client();
        let account_list = account_list;
        let usage_by_account = usage_by_account;
        let load_error = load_error;
        let loading = loading;
        loading.set(true);
        spawn(async move {
            let accounts_result = run_query(&client, Query::ListAccounts, |result| match result {
                QueryResult::Accounts(accounts) => Ok(accounts.accounts),
                _ => Err("unexpected accounts reply".to_owned()),
            })
            .await;
            let stats_result = run_query(&client, Query::GetStorageStats, |result| match result {
                QueryResult::StorageStats(stats) => Ok(stats.accounts),
                _ => Err("unexpected storage stats reply".to_owned()),
            })
            .await;

            match accounts_result {
                Ok(accounts) => {
                    account_list.set(Some(accounts));
                }
                Err(message) => load_error.set(Some(message)),
            }
            if let Ok(usages) = stats_result {
                let map = usages
                    .into_iter()
                    .map(|usage| (usage.account_id, usage))
                    .collect();
                usage_by_account.set(map);
            }
            loading.set(false);
        });
    });

    let connect_gdrive = {
        let local_error = local_error;
        let busy = busy;
        move |state: AppState| {
            let client = state.daemon_client();
            local_error.set(None);
            busy.set(true);
            spawn(async move {
                let result = match client.submit_command(Command::ConnectAccount {
                    provider: ProviderId::Gdrive,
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
        .gap_4()
        .p_4()
        .child(text("Accounts").text_lg().font_weight(FontWeight::SEMIBOLD))
        .child(
            text("Each card shows the signed-in identity, its role, and how much space is left.")
                .text_sm()
                .text_color(move || nsh_base::theme().muted_foreground),
        )
        .child(ui_button(
            ButtonVariant::Primary,
            ButtonSize::Medium,
            busy.get(),
            {
                let state = state.clone();
                move || connect_gdrive(state.clone())
            },
            text("Connect Google Drive"),
        ))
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
            view().flex_1().flex_col().gap_3().when_some(account_list.get(), |this, accounts| {
                if accounts.is_empty() {
                    this.child(
                        text("No connected accounts yet.")
                            .text_sm()
                            .text_color(move || nsh_base::theme().muted_foreground),
                    )
                } else {
                    let usage = usage_by_account.get();
                    let mut grid = view().flex_row().flex_wrap().gap_3().items_start();
                    let mut ordered = accounts;
                    ordered.sort_by(|left, right| {
                        role_rank(left.role)
                            .cmp(&role_rank(right.role))
                            .then_with(|| left.display_identifier.cmp(&right.display_identifier))
                    });
                    for account in ordered {
                        let reserved = usage
                            .get(&account.account_id)
                            .map(|entry| entry.reserved_bytes);
                        grid = grid.child(account_card(AccountCardProps {
                            summary: account,
                            reserved_bytes: reserved,
                        }));
                    }
                    this.child(section(
                        "Connected accounts",
                        "Master is the primary vault account. It cannot be removed while other accounts depend on it.",
                        grid,
                    ))
                }
            }),
        )
}

fn role_rank(role: AccountRole) -> u8 {
    match role {
        AccountRole::Master => 0,
        AccountRole::Secondary => 1,
        AccountRole::Backup => 2,
    }
}