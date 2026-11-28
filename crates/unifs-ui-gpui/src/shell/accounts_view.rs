use super::prelude::*;
use super::{Intent, Workspace};

impl Workspace {
    pub(crate) fn connect_more(&mut self, cx: &mut Context<Self>) {
        self.accounts_failure = None;
        self.submit(
            Command::ConnectAccount { provider: ProviderId::Gdrive, reconnect_account_id: None },
            Intent::ConnectMoreAccount,
            cx,
        );
    }

    pub(crate) fn reconnect_account(
        &mut self,
        account: &unifs_protocol::AccountSummary,
        cx: &mut Context<Self>,
    ) {
        self.accounts_failure = None;
        self.submit(
            Command::ConnectAccount {
                provider: account.provider,
                reconnect_account_id: Some(account.account_id),
            },
            Intent::ConnectMoreAccount,
            cx,
        );
    }

    pub(crate) fn disconnect_account(
        &mut self,
        account: unifs_protocol::AccountSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.entity().downgrade();
        let account_id = account.account_id;
        window.open_alert_dialog(cx, move |alert, _, _| {
            alert
                .title(format!("Disconnect \"{}\"?", account.display_identifier))
                .description(
                    "Unifs keeps this account's files but stops using it until you reconnect.",
                )
                .confirm()
                .ok_text("Disconnect")
                .on_ok({
                    let this = this.clone();
                    move |_, _, cx| {
                        let _ = this.update(cx, |this, cx| this.submit_disconnect(account_id, cx));
                        true
                    }
                })
        });
    }

    pub(crate) fn submit_disconnect(
        &mut self,
        account_id: unifs_types::AccountId,
        cx: &mut Context<Self>,
    ) {
        self.accounts_failure = None;
        self.submit(
            Command::DisconnectAccount { account_id },
            Intent::DisconnectAccount(account_id),
            cx,
        );
    }

    pub(crate) fn remove_account(
        &mut self,
        account: unifs_protocol::AccountSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.entity().downgrade();
        let account_id = account.account_id;
        window.open_alert_dialog(cx, move |alert, _, _| {
            alert
                .title(format!("Remove \"{}\"?", account.display_identifier))
                .description(
                    "This removes the account from the vault. Files stored only in this account are deleted permanently.",
                )
                .confirm()
                .ok_text("Remove")
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .on_ok({
                    let this = this.clone();
                    move |_, _, cx| {
                        let _ = this.update(cx, |this, cx| this.submit_remove(account_id, cx));
                        true
                    }
                })
        });
    }

    pub(crate) fn submit_remove(
        &mut self,
        account_id: unifs_types::AccountId,
        cx: &mut Context<Self>,
    ) {
        self.accounts_failure = None;
        self.submit(Command::RemoveAccount { account_id }, Intent::RemoveAccount(account_id), cx);
    }

    pub(crate) fn render_accounts(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let accounts = self.boot.accounts().unwrap_or(&[]);
        let mut view = v_flex().gap_3().p_4().size_full().child(
            h_flex()
                .justify_between()
                .items_center()
                .child(Label::new("Accounts").id("accounts-title"))
                .child(
                    Button::new("accounts-connect")
                        .label("Connect account")
                        .on_click(cx.listener(|this, _, _, cx| this.connect_more(cx))),
                ),
        );
        if let Some(failure) = self.accounts_failure.as_ref() {
            view =
                view.child(Alert::error("accounts-error", SharedString::from(failure.message())));
        }
        if accounts.is_empty() {
            view = view.child(Label::new("No accounts are connected.").id("accounts-empty"));
        }
        for (index, account) in accounts.iter().enumerate() {
            let account_id = account.account_id;
            let mut actions = h_flex().gap_2();
            if account.status == unifs_types::AccountStatus::Disconnected {
                actions = actions.child(
                    Button::new(format!("account-reconnect-{account_id}"))
                        .outline()
                        .label("Reconnect")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(account) =
                                this.boot.accounts().and_then(|accounts| accounts.get(index))
                            {
                                let account = account.clone();
                                this.reconnect_account(&account, cx);
                            }
                        })),
                );
                actions = actions.child(
                    Button::new(format!("account-remove-{account_id}"))
                        .danger()
                        .label("Remove")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(account) =
                                this.boot.accounts().and_then(|accounts| accounts.get(index))
                            {
                                let account = account.clone();
                                this.remove_account(account, window, cx);
                            }
                        })),
                );
            } else {
                actions = actions.child(
                    Button::new(format!("account-disconnect-{account_id}"))
                        .outline()
                        .label("Disconnect")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(account) =
                                this.boot.accounts().and_then(|accounts| accounts.get(index))
                            {
                                let account = account.clone();
                                this.disconnect_account(account, window, cx);
                            }
                        })),
                );
            }
            let usage = account.used_capacity_bytes.map_or_else(
                || "-".to_owned(),
                |used| match account.total_capacity_bytes {
                    Some(total) => {
                        format!(
                            "{} of {}",
                            dashboard::format_bytes(used),
                            dashboard::format_bytes(total)
                        )
                    }
                    None => dashboard::format_bytes(used),
                },
            );
            view = view.child(
                h_flex()
                    .id(format!("account-row-{account_id}"))
                    .test_support()
                    .w_full()
                    .flex_wrap()
                    .gap_4()
                    .items_center()
                    .px_3()
                    .py_2()
                    .rounded(cx.theme().radius)
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(Label::new(account.display_identifier.clone()))
                    .child(Label::new(format!("{:?}", account.role)))
                    .child(Label::new(format!("{:?}", account.status)))
                    .child(Label::new(usage))
                    .child(actions),
            );
        }
        view.into_any_element()
    }
}
