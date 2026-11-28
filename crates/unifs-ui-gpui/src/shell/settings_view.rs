use super::prelude::*;
use super::{Intent, Workspace};

impl Workspace {
    pub(crate) fn set_encryption_default(&mut self, mode: EncryptionMode, cx: &mut Context<Self>) {
        self.settings_failure = None;
        self.submit(Command::SetEncryptionDefault { mode }, Intent::SetEncryption(mode), cx);
    }

    pub(crate) fn render_settings(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let encryption = self.dashboard.encryption.unwrap_or(EncryptionMode::Plain);
        let encrypted = encryption == EncryptionMode::Encrypted;
        let session = match self.boot.session() {
            Some(unifs_protocol::SessionState::NoVault) => "No vault",
            Some(unifs_protocol::SessionState::Locked) => "Locked",
            Some(unifs_protocol::SessionState::Unlocked) => "Unlocked",
            None => "Unknown",
        };
        let vault =
            self.session_vault.map_or_else(|| "-".to_owned(), |vault_id| vault_id.to_string());
        let method =
            self.session_method.map_or_else(|| "-".to_owned(), |method| format!("{method:?}"));
        let revision = self
            .sync
            .last_revision()
            .map_or_else(|| "-".to_owned(), |revision| revision.0.to_string());
        let envelope = self
            .envelope_revision
            .map_or_else(|| "-".to_owned(), |revision| revision.0.to_string());
        let mut view = v_flex()
            .gap_3()
            .p_4()
            .size_full()
            .child(Label::new("Settings").id("settings-title"))
            .child(Label::new("Encryption default").id("settings-encryption-title"))
            .child(
                Switch::new("settings-encryption")
                    .checked(encrypted)
                    .label("Encrypt new files by default")
                    .on_change(cx.listener(|this, checked, _, cx| {
                        let mode = if *checked {
                            EncryptionMode::Encrypted
                        } else {
                            EncryptionMode::Plain
                        };
                        this.set_encryption_default(mode, cx);
                    })),
            )
            .child(Label::new("Session").id("settings-session-title"))
            .child(Label::new(format!("State: {session}")).id("settings-session"))
            .child(Label::new(format!("Vault: {vault}")).id("settings-vault"))
            .child(Label::new(format!("Unlock method: {method}")).id("settings-method"))
            .child(Label::new(format!("Vault revision: {revision}")).id("settings-revision"))
            .child(Label::new(format!("Envelope revision: {envelope}")).id("settings-envelope"))
            .child(
                Label::new("Password at launch is not configurable in this release.")
                    .id("settings-launch-note"),
            );
        if let Some(failure) = self.settings_failure.as_ref() {
            view =
                view.child(Alert::error("settings-error", SharedString::from(failure.message())));
        }
        view.into_any_element()
    }
}
