use super::prelude::*;
use super::{Intent, Workspace};

pub(crate) struct RemoveConfirm {
    pub account: protocol::AccountSummary,
    pub input: gpui_kit::Entity<InputState>,
    pub error: Option<&'static str>,
}

impl Workspace {
    pub(crate) fn dismiss_remove(&mut self, cx: &mut Context<Self>) {
        self.remove_confirm = None;
        cx.notify();
    }

    pub(crate) fn submit_typed_remove(&mut self, cx: &mut Context<Self>) {
        let Some(confirm) = self.remove_confirm.as_ref() else {
            return;
        };
        let typed = confirm.input.read(cx).value().trim().to_owned();
        if typed != confirm.account.display_identifier {
            if let Some(confirm) = self.remove_confirm.as_mut() {
                confirm.error = Some("Type the account identifier exactly as shown.");
            }
            cx.notify();
            return;
        }
        let account_id = confirm.account.account_id;
        self.remove_confirm = None;
        self.submit_remove(account_id, cx);
    }

    pub(crate) fn connect_more(&mut self, cx: &mut Context<Self>) {
        self.accounts_failure = None;
        self.accounts_notice = None;
        self.submit(
            Command::ConnectAccount { provider: self.ports.provider(), reconnect_account_id: None },
            Intent::ConnectMoreAccount,
            cx,
        );
    }

    pub(crate) fn reconnect_account(
        &mut self,
        account: protocol::AccountSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.entity().downgrade();
        let account_id = account.account_id;
        let provider = account.provider;
        let identifier = account.display_identifier.clone();
        window.open_alert_dialog(cx, move |alert, _, _| {
            alert
                .title(format!("Reconnect \"{identifier}\"?"))
                .description("Sign in again with this account. Only this account is reconnected.")
                .confirm()
                .ok_text("Reconnect")
                .on_ok({
                    let this = this.clone();
                    move |_, _, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.accounts_failure = None;
                            this.submit(
                                Command::ConnectAccount {
                                    provider,
                                    reconnect_account_id: Some(account_id),
                                },
                                Intent::ConnectMoreAccount,
                                cx,
                            );
                        });
                        true
                    }
                })
        });
    }

    pub(crate) fn disconnect_account(
        &mut self,
        account: protocol::AccountSummary,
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
        account_id: types::AccountId,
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
        account: protocol::AccountSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Type the account identifier"));
        self.remove_confirm = Some(RemoveConfirm { account, input, error: None });
        cx.notify();
    }

    pub(crate) fn submit_remove(&mut self, account_id: types::AccountId, cx: &mut Context<Self>) {
        self.accounts_failure = None;
        self.submit(Command::RemoveAccount { account_id }, Intent::RemoveAccount(account_id), cx);
    }

    pub(crate) fn render_accounts(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let accounts = self.boot.accounts().unwrap_or(&[]);
        let mut actions = h_flex().gap_2().child(
            Button::new("accounts-connect")
                .label("Connect account")
                .loading(self.onboarding.is_connecting())
                .disabled(self.onboarding.is_connecting())
                .on_click(cx.listener(|this, _, _, cx| this.connect_more(cx))),
        );
        if self.connect_request.is_some() {
            actions = actions.child(
                Button::new("accounts-cancel-connect")
                    .outline()
                    .label("Cancel")
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_connect(cx))),
            );
        }
        let mut view = v_flex().gap_3().p_4().size_full().child(
            h_flex()
                .justify_between()
                .items_center()
                .child(Label::new("Accounts").id("accounts-title"))
                .child(actions),
        );
        if let Some(failure) = self.accounts_failure.as_ref() {
            view =
                view.child(Alert::error("accounts-error", SharedString::from(failure.message())));
        }
        if let Some(notice) = self.accounts_notice {
            view = view.child(Label::new(notice).id("accounts-notice"));
        }
        if accounts.is_empty() {
            view = view.child(Label::new("No accounts are connected.").id("accounts-empty"));
        }
        for account in accounts {
            let account_id = account.account_id;
            let mut actions = h_flex().gap_2();
            if account.status == types::AccountStatus::Disconnected {
                actions = actions.child(
                    Button::new(format!("account-reconnect-{account_id}"))
                        .outline()
                        .label("Reconnect")
                        .on_click({
                            let account = account.clone();
                            cx.listener(move |this, _, window, cx| {
                                this.reconnect_account(account.clone(), window, cx);
                            })
                        }),
                );
            }
            if account.status == types::AccountStatus::Disconnected
                || account.role == types::AccountRole::Master
            {
                actions = actions.child(
                    Button::new(format!("account-remove-{account_id}"))
                        .danger()
                        .label("Remove")
                        .on_click({
                            let account = account.clone();
                            cx.listener(move |this, _, window, cx| {
                                this.remove_account(account.clone(), window, cx);
                            })
                        }),
                );
            } else {
                actions = actions.child(
                    Button::new(format!("account-disconnect-{account_id}"))
                        .outline()
                        .label("Disconnect")
                        .on_click({
                            let account = account.clone();
                            cx.listener(move |this, _, window, cx| {
                                this.disconnect_account(account.clone(), window, cx);
                            })
                        }),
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
        if let Some(panel) = self.render_remove_confirm(cx) {
            view = view.child(panel);
        }
        view = view.child(self.render_storage_summary(cx));
        view.into_any_element()
    }
    pub(crate) fn render_remove_confirm(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        let confirm = self.remove_confirm.as_ref()?;
        let master = confirm.account.role == types::AccountRole::Master;
        let mut panel = v_flex()
            .id("account-remove-confirm")
            .test_support()
            .gap_2()
            .p_3()
            .border_1()
            .border_color(cx.theme().danger)
            .child(
                Label::new(format!(
                    "Remove \"{}\"?",
                    confirm.account.display_identifier
                ))
                .id("account-remove-title"),
            )
            .child(Label::new(
                "This removes the account from the vault. Files stored only in this account are deleted permanently.",
            ));
        if master {
            panel = panel.child(
                div()
                    .id("account-remove-master-warning")
                    .test_support()
                    .child(Alert::error(
                        "account-remove-master-warning-alert",
                        "This is the master account. Removing it removes the vault entry point for every device; other accounts are not removed.",
                    )),
            );
        }
        panel = panel
            .child(
                Label::new(format!("Type \"{}\" to confirm.", confirm.account.display_identifier))
                    .id("account-remove-hint"),
            )
            .child(Input::new(&confirm.input).id("account-remove-input"));
        if let Some(error) = confirm.error {
            panel = panel.child(Label::new(error).id("account-remove-error"));
        }
        panel = panel.child(
            h_flex()
                .gap_2()
                .child(
                    Button::new("account-remove-submit")
                        .danger()
                        .label("Remove")
                        .on_click(cx.listener(|this, _, _, cx| this.submit_typed_remove(cx))),
                )
                .child(
                    Button::new("account-remove-cancel")
                        .ghost()
                        .label("Cancel")
                        .on_click(cx.listener(|this, _, _, cx| this.dismiss_remove(cx))),
                ),
        );
        Some(panel.into_any_element())
    }
}
