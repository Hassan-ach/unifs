use super::prelude::*;
use super::{Intent, Workspace};

impl Workspace {
    pub(crate) fn choose_encryption(&mut self, mode: EncryptionMode, cx: &mut Context<Self>) {
        self.settings_draft = Some(mode);
        self.settings_failure = None;
        cx.notify();
    }

    pub(crate) fn save_encryption(&mut self, cx: &mut Context<Self>) {
        if self.settings_saving {
            return;
        }
        let Some(mode) = self.settings_draft else {
            return;
        };
        self.settings_saving = true;
        self.settings_failure = None;
        self.submit(Command::SetEncryptionDefault { mode }, Intent::SetEncryption(mode), cx);
        cx.notify();
    }

    fn draft_encryption(&self) -> EncryptionMode {
        self.settings_draft.or(self.dashboard.encryption).unwrap_or(EncryptionMode::Plain)
    }

    fn environment_row(
        &self,
        id: &'static str,
        label: &'static str,
        path: &std::path::Path,
    ) -> impl IntoElement {
        let text = path.display().to_string();
        h_flex()
            .id(id)
            .test_support()
            .gap_2()
            .items_center()
            .child(Label::new(format!("{label}: {text}")).id(format!("{id}-path")))
            .child(Clipboard::new(format!("{id}-copy")).value(text))
    }

    pub(crate) fn render_settings(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let encryption = self.draft_encryption();
        let encrypted = encryption == EncryptionMode::Encrypted;
        let dirty =
            self.settings_draft.is_some_and(|draft| Some(draft) != self.dashboard.encryption);
        let session = match self.boot.session() {
            Some(protocol::SessionState::NoVault) => "No vault",
            Some(protocol::SessionState::Locked) => "Locked",
            Some(protocol::SessionState::Unlocked) => "Unlocked",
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
                Radio::new("settings-encryption-encrypted")
                    .label("Encrypt new files by default")
                    .checked(encrypted)
                    .on_click(cx.listener(|this, checked, _, cx| {
                        if *checked {
                            this.choose_encryption(EncryptionMode::Encrypted, cx);
                        }
                    })),
            )
            .child(
                Radio::new("settings-encryption-plain")
                    .label("Store new files unencrypted by default")
                    .checked(!encrypted)
                    .on_click(cx.listener(|this, checked, _, cx| {
                        if *checked {
                            this.choose_encryption(EncryptionMode::Plain, cx);
                        }
                    })),
            )
            .child(
                Button::new("settings-save")
                    .primary()
                    .label("Save")
                    .loading(self.settings_saving)
                    .disabled(self.settings_saving || !dirty)
                    .on_click(cx.listener(|this, _, _, cx| this.save_encryption(cx))),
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
            )
            .child(Label::new("Environment").id("settings-environment-title"));
        if let Some(environment) = self.ports.environment() {
            view = view
                .child(self.environment_row(
                    "settings-env-config",
                    "Config",
                    &environment.config_path,
                ))
                .child(self.environment_row("settings-env-data", "Data", &environment.data_dir))
                .child(self.environment_row("settings-env-cache", "Cache", &environment.cache_dir))
                .child(
                    Label::new(format!(
                        "Google Drive configured: {}",
                        if environment.gdrive_configured { "yes" } else { "no" }
                    ))
                    .id("settings-env-gdrive"),
                );
        } else {
            view = view.child(
                Label::new("Environment information is unavailable.").id("settings-env-none"),
            );
        }
        if let Some(failure) = self.settings_failure.as_ref() {
            view =
                view.child(Alert::error("settings-error", SharedString::from(failure.message())));
        }
        view.into_any_element()
    }
}
