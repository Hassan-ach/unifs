use nsh_core::prelude::*;
use types::EncryptionMode;

use crate::state::AppState;

#[derive(Clone)]
pub struct SettingsContext {
    pub state: AppState,
    pub encryption: Signal<EncryptionMode>,
    pub warnings: Signal<Vec<String>>,
    pub copies_present: Signal<u8>,
    pub copies_total: Signal<u8>,
    pub recovery_loaded: Signal<bool>,
    pub load_error: Signal<Option<String>>,
    pub action_error: Signal<Option<String>>,
    pub action_ok: Signal<Option<String>>,
    pub loaded: Signal<bool>,
    pub busy: Signal<bool>,
    pub current_password: Signal<String>,
    pub new_password: Signal<String>,
    pub vault_password: Signal<String>,
    pub unused_confirm: Signal<String>,
    pub pending_keys: Signal<Option<Vec<String>>>,
    pub keys_dialog_open: Signal<bool>,
}

impl SettingsContext {
    pub fn new(state: AppState) -> Self {
        Self {
            state,
            encryption: signal(EncryptionMode::Encrypted),
            warnings: signal(Vec::new()),
            copies_present: signal(0u8),
            copies_total: signal(0u8),
            recovery_loaded: signal(false),
            load_error: signal(None::<String>),
            action_error: signal(None::<String>),
            action_ok: signal(None::<String>),
            loaded: signal(false),
            busy: signal(false),
            current_password: signal(String::new()),
            new_password: signal(String::new()),
            vault_password: signal(String::new()),
            unused_confirm: signal(String::new()),
            pending_keys: signal(None::<Vec<String>>),
            keys_dialog_open: signal(false),
        }
    }

    pub fn mount_reload_effect(&self) {
        let state = self.state.clone();
        let reload = self.reload();
        let recovery_loaded = self.recovery_loaded;
        let loaded = self.loaded;
        effect(move || {
            if !state.connection_status().get().is_connected() {
                recovery_loaded.set(false);
                loaded.set(false);
                return;
            }
            let _ = state.session_epoch().get();
            reload();
        });
    }
}
