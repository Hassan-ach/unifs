use nsh_core::prelude::*;
use protocol::{Command, Query, QueryResult, SettingsSnapshot, StorageStatsReport};
use types::EncryptionMode;

use crate::services::daemon_command::run_command;
use crate::services::format::format_bytes;
use crate::services::protocol_ui::run_query;
use crate::state::AppState;
use crate::ui::{button as ui_button, error_banner, section, ButtonSize, ButtonVariant};

pub struct SettingsProps {
    pub state: AppState,
}

pub fn settings(props: SettingsProps) -> impl IntoElement {
    let state = props.state.clone();
    let snapshot = signal(None::<SettingsSnapshot>);
    let storage = signal(None::<StorageStatsReport>);
    let load_error = signal(None::<String>);
    let action_error = signal(None::<String>);
    let loading = signal(false);
    let busy = signal(false);

    let state_loader = state.clone();
    effect(move || {
        let connected = state_loader.connection_status().get().is_connected();
        let epoch = state_loader.session_epoch().get();
        if !connected {
            snapshot.set(None);
            storage.set(None);
            return;
        }
        let _ = epoch;
        let client = state_loader.daemon_client();
        let snapshot = snapshot;
        let storage = storage;
        let load_error = load_error;
        let loading = loading;
        loading.set(true);
        spawn(async move {
            let settings_result = run_query(&client, Query::GetSettings, |result| match result {
                QueryResult::Settings(settings) => Ok(settings),
                _ => Err("unexpected settings reply".to_owned()),
            })
            .await;
            let storage_result = run_query(&client, Query::GetStorageStats, |result| match result {
                QueryResult::StorageStats(stats) => Ok(stats),
                _ => Err("unexpected storage stats reply".to_owned()),
            })
            .await;
            loading.set(false);
            match (settings_result, storage_result) {
                (Ok(settings), Ok(stats)) => {
                    snapshot.set(Some(settings));
                    storage.set(Some(stats));
                    load_error.set(None);
                }
                (Err(message), _) | (_, Err(message)) => load_error.set(Some(message)),
            }
        });
    });

    let set_encryption: std::rc::Rc<dyn Fn(EncryptionMode)> = {
        let state = state.clone();
        let snapshot = snapshot;
        let action_error = action_error;
        let busy = busy;
        std::rc::Rc::new(move |mode: EncryptionMode| {
            let client = state.daemon_client();
            action_error.set(None);
            busy.set(true);
            spawn(async move {
                match run_command(&client, Command::SetEncryptionDefault { mode }).await {
                    Ok(()) => {
                        snapshot.update(|current| {
                            if let Some(settings) = current {
                                settings.encryption_default = mode;
                            }
                        });
                    }
                    Err(message) => action_error.set(Some(message)),
                }
                busy.set(false);
            });
        })
    };

    view()
        .flex_1()
        .flex_col()
        .gap_4()
        .p_4()
        .child(text("Settings").text_lg().font_weight(FontWeight::SEMIBOLD))
        .child(
            text("Vault preferences and how much cloud storage you are using.")
                .text_sm()
                .text_color(move || nsh_base::theme().muted_foreground),
        )
        .when_some(load_error.get(), |this, message| this.child(error_banner(message)))
        .when_some(action_error.get(), |this, message| this.child(error_banner(message)))
        .child(when(
            move || loading.get() && snapshot.get().is_none(),
            || {
                text("Loading settings…")
                    .text_sm()
                    .text_color(move || nsh_base::theme().muted_foreground)
            },
        ))
        .when_some(snapshot.get(), |this, settings| {
            let encryption_default = settings.encryption_default;
            this.child(section(
                "New file encryption",
                "Default for uploads when you do not choose per file.",
                view()
                    .flex_row()
                    .gap_2()
                    .child(ui_button(
                        if encryption_default == EncryptionMode::Encrypted {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Secondary
                        },
                        ButtonSize::Medium,
                        busy.get(),
                        {
                            let set_encryption = set_encryption.clone();
                            move || set_encryption(EncryptionMode::Encrypted)
                        },
                        text("Encrypted"),
                    ))
                    .child(ui_button(
                        if encryption_default == EncryptionMode::Plain {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Secondary
                        },
                        ButtonSize::Medium,
                        busy.get(),
                        {
                            let set_encryption = set_encryption.clone();
                            move || set_encryption(EncryptionMode::Plain)
                        },
                        text("Plain"),
                    )),
            ))
            .child(setting_row(
                "Password at launch",
                if settings.password_at_launch {
                    "Required when the daemon starts"
                } else {
                    "Not required at launch"
                },
            ))
        })
        .when_some(storage.get(), |this, stats| {
            let used = format_bytes(stats.used_capacity_bytes);
            let total = format_bytes(stats.total_capacity_bytes);
            let available = format_bytes(stats.available_bytes);
            this.child(section(
                "Storage",
                "Totals across connected accounts.",
                view()
                    .flex_col()
                    .gap_2()
                    .child(metric_row("Used", &used))
                    .child(metric_row("Capacity", &total))
                    .child(metric_row("Available", &available))
                    .child(
                        text(format!("Accounts: {}", stats.accounts.len()))
                            .text_xs()
                            .text_color(move || nsh_base::theme().muted_foreground),
                    ),
            ))
        })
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

fn metric_row(label: &'static str, value: &str) -> impl IntoElement {
    let value = value.to_owned();
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            text(label)
                .text_sm()
                .text_color(move || nsh_base::theme().muted_foreground),
        )
        .child(text(value).text_sm().text_color(move || nsh_base::theme().foreground))
}