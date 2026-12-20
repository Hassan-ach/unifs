use nsh_core::prelude::*;

use crate::state::AppState;
use crate::ui::{error_notice, ok_notice, theme, workspace_page};

mod actions;
mod context;
mod password;
mod recovery;
mod uploads;
mod vault_key;

pub use context::SettingsContext;

pub struct SettingsProps {
    pub state: AppState,
}

pub fn settings(props: SettingsProps) -> impl IntoElement {
    let context = SettingsContext::new(props.state);
    context.mount_reload_effect();

    let loaded_context = context.clone();
    let recovery_context = context.clone();
    let keys_context = context.clone();
    let warnings_context = context.clone();
    workspace_page(
        "Settings",
        "Vault password, encryption, and recovery.",
        view()
            .flex_col()
            .gap_4()
            .child(error_notice(context.load_error))
            .child(error_notice(context.action_error))
            .child(ok_notice(context.action_ok))
            .child(when(move || !warnings_context.warnings.get().is_empty(), {
                let context = warnings_context.clone();
                move || {
                    view().flex_col().gap_1().child(each(
                        move || context.warnings.get(),
                        |warning: &String| warning.clone(),
                        move |warning, _index| {
                            text(warning.get())
                                .text_xs()
                                .text_color(move || theme().muted_foreground)
                        },
                    ))
                }
            }))
            .child(when(
                move || !loaded_context.loaded.get(),
                || {
                    text("Loading settings…")
                        .text_sm()
                        .text_color(move || crate::ui::theme().muted_foreground)
                },
            ))
            .child(when(move || loaded_context.loaded.get(), {
                let context = loaded_context.clone();
                move || uploads::uploads_section(context.clone())
            }))
            .child(password::password_section(context.clone()))
            .child(when(move || recovery_context.recovery_loaded.get(), {
                let context = recovery_context.clone();
                move || recovery::recovery_section(context.clone())
            }))
            .child(vault_key::vault_key_section(context.clone()))
            .child(when(
                move || {
                    keys_context.keys_dialog_open.get() && keys_context.pending_keys.get().is_some()
                },
                {
                    let context = keys_context.clone();
                    move || recovery::keys_dialog(context.clone())
                },
            )),
    )
}
