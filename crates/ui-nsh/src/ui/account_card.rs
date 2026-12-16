use std::rc::Rc;

use nsh_base::theme;
use nsh_core::element::desktop::MenuItem;
use nsh_core::prelude::*;
use protocol::AccountSummary;
use types::{AccountRole, AccountStatus, ProviderId};

use crate::services::format::format_bytes;
use crate::ui::popup_menu;

pub struct AccountCardProps {
    pub summary: AccountSummary,
    pub reserved_bytes: Option<u64>,
    pub menu_items: Rc<dyn Fn() -> Vec<MenuItem>>,
}

pub fn account_card(props: AccountCardProps) -> impl IntoElement {
    let identifier = props.summary.display_identifier.clone();
    let provider = provider_label(props.summary.provider);
    let is_master = props.summary.role == AccountRole::Master;
    let status = account_status_label(props.summary.status);
    let role_line = account_role_label(props.summary.role);
    let menu_items = props.menu_items;

    let used_line = props
        .summary
        .used_capacity_bytes
        .map(format_bytes)
        .unwrap_or_else(|| "—".to_owned());
    let total = props.summary.total_capacity_bytes;
    let available_line = match (total, props.summary.used_capacity_bytes) {
        (Some(cap), Some(used)) => format_bytes(cap.saturating_sub(used)),
        _ => "—".to_owned(),
    };
    let capacity_line = total.map(format_bytes).unwrap_or_else(|| "Unknown".to_owned());
    let reserved_line = props.reserved_bytes.map(format_bytes);

    popup_menu::context_menu_layer(
        menu_items.clone(),
        view()
            .w(px(280.0))
            .flex_col()
            .gap_3()
            .p_4()
            .rounded(move || theme().radius)
            .bg(move || theme().card)
            .border_1()
            .border_color(move || {
                if is_master {
                    theme().primary.opacity(0.35)
                } else {
                    theme().border
                }
            })
            .child(
                view()
                    .flex_row()
                    .items_start()
                    .gap_2()
                    .child(
                        view()
                            .flex_col()
                            .gap_1()
                            .flex_1()
                            .child(
                                text(identifier)
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().foreground),
                            )
                            .child(
                                text(format!("{provider} · {role_line}"))
                                    .text_xs()
                                    .text_color(move || theme().muted_foreground),
                            ),
                    )
                    .child(when(
                        move || is_master,
                        || role_pill("Master", true),
                    ))
                    .child(popup_menu::overflow_trigger("More", menu_items)),
            )
            .child(
                view()
                    .flex_col()
                    .gap_2()
                    .child(metric("Used", used_line))
                    .child(metric("Available", available_line))
                    .child(metric("Capacity", capacity_line))
                    .when_some(reserved_line, |this, line| this.child(metric("Reserved", line)))
                    .child(
                        text(status)
                            .text_xs()
                            .text_color(move || theme().muted_foreground),
                    ),
            ),
    )
}

fn role_pill(label: &'static str, master: bool) -> impl IntoElement {
    view()
        .px(px(8.0))
        .py(px(4.0))
        .rounded(move || theme().radius)
        .bg(move || {
            if master {
                theme().primary.opacity(0.15)
            } else {
                theme().secondary
            }
        })
        .child(
            text(label).text_xs().font_weight(FontWeight::SEMIBOLD).text_color(move || {
                if master {
                    theme().primary
                } else {
                    theme().muted_foreground
                }
            }),
        )
}

fn metric(label: &'static str, value: String) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            text(label)
                .text_xs()
                .text_color(move || theme().muted_foreground),
        )
        .child(text(value).text_xs().text_color(move || theme().foreground))
}

fn account_status_label(status: AccountStatus) -> &'static str {
    match status {
        AccountStatus::Active => "Active",
        AccountStatus::Disconnected => "Disconnected",
    }
}

fn account_role_label(role: AccountRole) -> &'static str {
    match role {
        AccountRole::Master => "Master account",
        AccountRole::Secondary => "Secondary",
        AccountRole::Backup => "Backup",
    }
}

fn provider_label(provider: ProviderId) -> &'static str {
    match provider {
        ProviderId::Local => "Local",
        ProviderId::Gdrive => "Google Drive",
    }
}