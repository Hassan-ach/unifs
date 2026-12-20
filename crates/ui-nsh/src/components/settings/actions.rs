use std::rc::Rc;

use nsh_core::file_dialog::SaveDialog;
use nsh_core::prelude::*;
use protocol::{Command, Query, QueryResult, RecoveryKeySet};

use crate::services::daemon_command::run_command;
use crate::services::protocol_ui::run_query;

use super::SettingsContext;

impl SettingsContext {
    pub fn reload(&self) -> Rc<dyn Fn()> {
        let state = self.state.clone();
        let encryption = self.encryption;
        let warnings = self.warnings;
        let copies_present = self.copies_present;
        let copies_total = self.copies_total;
        let recovery_loaded = self.recovery_loaded;
        let load_error = self.load_error;
        let loaded = self.loaded;
        Rc::new(move || {
            let client = state.daemon_client();
            spawn(async move {
                let settings_result =
                    run_query(&client, Query::GetSettings, |result| match result {
                        QueryResult::Settings(settings) => Ok(settings),
                        _ => Err("unexpected settings reply".to_owned()),
                    })
                    .await;
                let recovery_result =
                    run_query(&client, Query::GetRecoveryStatus, |result| match result {
                        QueryResult::RecoveryStatus(status) => Ok(status),
                        _ => Err("unexpected recovery reply".to_owned()),
                    })
                    .await;
                match settings_result {
                    Ok(settings) => {
                        encryption.set(settings.encryption_default);
                        warnings.set(settings.warnings);
                        load_error.set(None);
                        loaded.set(true);
                    }
                    Err(message) => {
                        loaded.set(false);
                        load_error.set(Some(message));
                    }
                }
                match recovery_result {
                    Ok(status) => {
                        copies_present.set(status.copies_present);
                        copies_total.set(status.copies_total);
                        recovery_loaded.set(true);
                    }
                    Err(message) => {
                        recovery_loaded.set(false);
                        if load_error.get().is_none() {
                            load_error.set(Some(message));
                        }
                    }
                }
            });
        })
    }

    pub fn run_simple_command(&self) -> Rc<dyn Fn(Command, &'static str)> {
        let state = self.state.clone();
        let reload = self.reload();
        let action_error = self.action_error;
        let action_ok = self.action_ok;
        let busy = self.busy;
        Rc::new(move |command: Command, ok_message: &'static str| {
            let client = state.daemon_client();
            action_error.set(None);
            action_ok.set(None);
            busy.set(true);
            let reload = reload.clone();
            spawn(async move {
                match run_command(&client, command).await {
                    Ok(()) => {
                        action_ok.set(Some(ok_message.to_owned()));
                        reload();
                    }
                    Err(message) => action_error.set(Some(message)),
                }
                busy.set(false);
            });
        })
    }

    pub fn show_keys(&self) -> Rc<dyn Fn(RecoveryKeySet)> {
        let pending_keys = self.pending_keys;
        let keys_dialog_open = self.keys_dialog_open;
        Rc::new(move |keys: RecoveryKeySet| {
            pending_keys
                .set(Some(keys.keys().iter().map(|key| key.expose_secret().to_owned()).collect()));
            keys_dialog_open.set(true);
        })
    }

    pub fn download_keys(&self) -> Rc<dyn Fn()> {
        let state = self.state.clone();
        let reload = self.reload();
        let pending_keys = self.pending_keys;
        let keys_dialog_open = self.keys_dialog_open;
        let busy = self.busy;
        let action_error = self.action_error;
        let action_ok = self.action_ok;
        Rc::new(move || {
            let Some(keys) = pending_keys.get() else {
                return;
            };
            let client = state.daemon_client();
            let reload = reload.clone();
            busy.set(true);
            action_error.set(None);
            spawn(async move {
                let destination = match pick_save_path(
                    SaveDialog::new()
                        .file_name("unifs-recovery-keys.txt")
                        .title("Save recovery keys"),
                )
                .await
                {
                    Ok(Some(path)) => path,
                    Ok(None) => {
                        busy.set(false);
                        return;
                    }
                    Err(message) => {
                        action_error.set(Some(message));
                        busy.set(false);
                        return;
                    }
                };
                let body = keys
                    .iter()
                    .enumerate()
                    .map(|(index, key)| format!("{}. {key}", index + 1))
                    .collect::<Vec<_>>()
                    .join("\n");
                if let Err(error) = std::fs::write(&destination, body) {
                    action_error.set(Some(format!("Could not save the keys: {error}")));
                    busy.set(false);
                    return;
                }
                match run_command(&client, Command::ConfirmRecoveryKeysSaved).await {
                    Ok(()) => {
                        pending_keys.set(None);
                        keys_dialog_open.set(false);
                        action_ok.set(Some("Recovery keys saved".to_owned()));
                        reload();
                    }
                    Err(message) => action_error.set(Some(message)),
                }
                busy.set(false);
            });
        })
    }
}
