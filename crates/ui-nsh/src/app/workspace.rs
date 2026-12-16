use crate::components::accounts::accounts;
use crate::components::file_browser::file_browser;
use crate::components::operations::operations;
use crate::components::settings::settings;
use crate::state::AppState;
use crate::ui::theme;
use crate::ui::{tab_bar, tab_item};
use nsh_core::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UnlockedTab {
    Files,
    Accounts,
    Settings,
    Operations,
}

pub fn unlocked_shell(state: AppState, tab: Signal<UnlockedTab>) -> impl IntoElement {
    view()
        .flex_1()
        .flex_col()
        .min_h(px(0.0))
        .child(
            view()
                .flex_col()
                .gap_2()
                .px_4()
                .pt_4()
                .pb_3()
                .border_b_1()
                .border_color(move || theme().border)
                .child(
                    text("Vault")
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(
                    tab_bar("Workspace")
                        .child(tab_item(tab, UnlockedTab::Files, "Files"))
                        .child(tab_item(tab, UnlockedTab::Accounts, "Accounts"))
                        .child(tab_item(tab, UnlockedTab::Settings, "Settings"))
                        .child(tab_item(tab, UnlockedTab::Operations, "Operations")),
                ),
        )
        .child(unlocked_tab_content(tab, state))
}

fn unlocked_tab_content(tab: Signal<UnlockedTab>, state: AppState) -> impl IntoElement {
    let files = state.clone();
    let accounts_state = state.clone();
    let settings_state = state.clone();
    let operations_state = state;
    view()
        .flex_1()
        .flex_col()
        .min_h(px(0.0))
        .child(when(move || tab.get() == UnlockedTab::Files, {
            let files = files.clone();
            move || {
                view().flex_1().min_h(px(0.0)).child(file_browser(
                    crate::components::file_browser::FileBrowserProps { state: files.clone() },
                ))
            }
        }))
        .child(when(move || tab.get() == UnlockedTab::Accounts, {
            let accounts_state = accounts_state.clone();
            move || {
                view().flex_1().min_h(px(0.0)).child(accounts(
                    crate::components::accounts::AccountsProps { state: accounts_state.clone() },
                ))
            }
        }))
        .child(when(move || tab.get() == UnlockedTab::Settings, {
            let settings_state = settings_state.clone();
            move || {
                view().flex_1().min_h(px(0.0)).child(settings(
                    crate::components::settings::SettingsProps { state: settings_state.clone() },
                ))
            }
        }))
        .child(when(move || tab.get() == UnlockedTab::Operations, {
            let operations_state = operations_state.clone();
            move || {
                view().flex_1().min_h(px(0.0)).child(operations(
                    crate::components::operations::OperationsProps {
                        state: operations_state.clone(),
                    },
                ))
            }
        }))
}
