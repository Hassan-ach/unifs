use std::collections::HashMap;
use std::rc::Rc;

use nsh_base::theme;
use nsh_core::element::desktop::MenuItem;
use nsh_core::prelude::*;
use protocol::{AccountSummary, AccountUsage, Command, Query, QueryResult, RequestEvent};
use types::{AccountId, AccountRole, ProviderId};

use crate::services::daemon_command::run_command;
use crate::services::protocol_ui::{await_terminal_command, run_query, user_facing_error};
use crate::state::AppState;
use crate::ui::{
    account_card, button as ui_button, error_notice, file_row::menu_item, workspace_page,
    AccountCardProps, ButtonSize, ButtonVariant,
};

pub struct AccountsProps {
    pub state: AppState,
}

pub fn accounts(props: AccountsProps) -> impl IntoElement {
    let state = props.state.clone();
    let local_error = signal(None::<String>);
    let busy = signal(false);
    let account_list = signal(Vec::<AccountSummary>::new());
    let usage_by_account = signal(HashMap::<AccountId, AccountUsage>::new());
    let load_error = signal(None::<String>);
    let loaded = signal(false);

    let reload_accounts: Rc<dyn Fn()> = {
        let state = state.clone();
        Rc::new(move || {
            let client = state.daemon_client();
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
                loaded.set(true);
                match accounts_result {
                    Ok(accounts) => {
                        account_list.set(accounts);
                        load_error.set(None);
                    }
                    Err(message) => load_error.set(Some(message)),
                }
                if let Ok(usages) = stats_result {
                    usage_by_account.set(
                        usages
                            .into_iter()
                            .map(|usage| (usage.account_id, usage))
                            .collect(),
                    );
                }
            });
        })
    };

    let state_loader = state.clone();
    let reload_accounts_effect = reload_accounts.clone();
    effect(move || {
        let connected = state_loader.connection_status().get().is_connected();
        let epoch = state_loader.session_epoch().get();
        if !connected {
            account_list.set(Vec::new());
            usage_by_account.set(HashMap::new());
            loaded.set(false);
            return;
        }
        let _ = epoch;
        reload_accounts_effect();
    });

    let connect_gdrive: Rc<dyn Fn(AppState)> = {
        let reload_accounts = reload_accounts.clone();
        Rc::new(move |state: AppState| {
            let client = state.daemon_client();
            local_error.set(None);
            busy.set(true);
            let reload_accounts = reload_accounts.clone();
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
                    Ok(RequestEvent::Completed(_)) => {
                        state.bump_session();
                        reload_accounts();
                    }
                    Ok(RequestEvent::Failed(error)) => {
                        local_error.set(Some(user_facing_error(&error)));
                    }
                    Ok(_) => local_error.set(Some("Unexpected connect-account response".to_owned())),
                    Err(message) => local_error.set(Some(message)),
                }
            });
        })
    };

    let disconnect_account = Rc::new({
        let state = state.clone();
        let reload_accounts = reload_accounts.clone();
        move |account_id: AccountId| {
            let client = state.daemon_client();
            let state = state.clone();
            let reload_accounts = reload_accounts.clone();
            spawn(async move {
                match run_command(&client, Command::DisconnectAccount { account_id }).await {
                    Ok(()) => {
                        state.bump_session();
                        reload_accounts();
                    }
                    Err(message) => local_error.set(Some(message)),
                }
            });
        }
    });

    let remove_account = Rc::new({
        let state = state.clone();
        let reload_accounts = reload_accounts.clone();
        move |account_id: AccountId| {
            let client = state.daemon_client();
            let state = state.clone();
            let reload_accounts = reload_accounts.clone();
            spawn(async move {
                match run_command(&client, Command::RemoveAccount { account_id }).await {
                    Ok(()) => {
                        state.bump_session();
                        reload_accounts();
                    }
                    Err(message) => local_error.set(Some(message)),
                }
            });
        }
    });

    workspace_page(
        "Accounts",
        "Google Drive storage connected to this vault.",
        view()
            .flex_col()
            .gap_4()
            .child(
                view()
                    .flex_row()
                    .gap_2()
                    .child(ui_button(
                        ButtonVariant::Primary,
                        ButtonSize::Medium,
                        move || busy.get(),
                        {
                            let state = state.clone();
                            let connect_gdrive = connect_gdrive.clone();
                            move || connect_gdrive(state.clone())
                        },
                        text("Connect Google Drive"),
                    ))
                    .child(ui_button(
                        ButtonVariant::Secondary,
                        ButtonSize::Medium,
                        || false,
                        {
                            let reload_accounts = reload_accounts.clone();
                            move || reload_accounts()
                        },
                        text("Refresh"),
                    )),
            )
            .child(error_notice(local_error))
            .child(error_notice(load_error))
            .child(when(
                move || !loaded.get(),
                || {
                    text("Loading accounts…")
                        .text_sm()
                        .text_color(move || theme().muted_foreground)
                },
            ))
            .child(when(
                move || loaded.get() && account_list.get().is_empty(),
                || {
                    text("No connected accounts yet.")
                        .text_sm()
                        .text_color(move || theme().muted_foreground)
                },
            ))
            .child(view().flex_row().flex_wrap().gap_3().items_start().child(each(
                move || {
                    let mut ordered = account_list.get();
                    ordered.sort_by(|left, right| {
                        role_rank(left.role)
                            .cmp(&role_rank(right.role))
                            .then_with(|| left.display_identifier.cmp(&right.display_identifier))
                    });
                    ordered
                },
                |account| account.account_id,
                {
                    let usage_by_account = usage_by_account;
                    let disconnect_account = disconnect_account.clone();
                    let remove_account = remove_account.clone();
                    move |account, _index| {
                        let summary: AccountSummary = account.get();
                        let reserved = usage_by_account
                            .get()
                            .get(&summary.account_id)
                            .map(|entry| entry.reserved_bytes);
                        account_card(AccountCardProps {
                            summary: summary.clone(),
                            reserved_bytes: reserved,
                            menu_items: account_menu_items(
                                &summary,
                                disconnect_account.clone(),
                                remove_account.clone(),
                            ),
                        })
                    }
                },
            ))),
    )
}

fn account_menu_items(
    summary: &AccountSummary,
    disconnect: Rc<dyn Fn(AccountId)>,
    remove: Rc<dyn Fn(AccountId)>,
) -> Rc<dyn Fn() -> Vec<MenuItem>> {
    let account_id = summary.account_id;
    let is_master = summary.role == AccountRole::Master;
    Rc::new(move || {
        let mut items = Vec::new();
        if !is_master {
            let disconnect = disconnect.clone();
            items.push(menu_item(
                "Disconnect",
                false,
                Rc::new(move || disconnect(account_id)),
            ));
            let remove = remove.clone();
            items.push(menu_item(
                "Remove from vault",
                true,
                Rc::new(move || remove(account_id)),
            ));
        } else {
            items.push(MenuItem::new("Master account").disabled(true));
        }
        items
    })
}

fn role_rank(role: AccountRole) -> u8 {
    match role {
        AccountRole::Master => 0,
        AccountRole::Secondary => 1,
        AccountRole::Backup => 2,
    }
}
