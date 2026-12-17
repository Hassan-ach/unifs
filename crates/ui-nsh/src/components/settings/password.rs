use nsh_core::prelude::*;
use protocol::{Command, SecretString};

use crate::ui::{
    button as ui_button, password_input, section, ButtonSize, ButtonVariant, PasswordInputProps,
};

use super::SettingsContext;

pub fn password_section(context: SettingsContext) -> impl IntoElement {
    let current_password = context.current_password;
    let new_password = context.new_password;
    let unused_confirm = context.unused_confirm;
    let busy = context.busy;
    let action_error = context.action_error;
    let run = context.run_simple_command();
    section(
        "Password",
        "Change the password used to unlock this vault.",
        view()
            .flex_col()
            .gap_3()
            .child(password_input(PasswordInputProps {
                label: "Current password".to_owned(),
                placeholder: "Current password".to_owned(),
                value: current_password,
                confirm: false,
                confirm_value: unused_confirm,
            }))
            .child(password_input(PasswordInputProps {
                label: "New password".to_owned(),
                placeholder: "New password".to_owned(),
                value: new_password,
                confirm: false,
                confirm_value: unused_confirm,
            }))
            .child(ui_button(
                ButtonVariant::Primary,
                ButtonSize::Medium,
                move || busy.get(),
                move || {
                    let current = current_password.get();
                    let new_p = new_password.get();
                    if current.is_empty() || new_p.is_empty() {
                        action_error.set(Some("Enter current and new password".to_owned()));
                        return;
                    }
                    run(
                        Command::ChangePassword {
                            current_password: SecretString::new(current),
                            new_password: SecretString::new(new_p),
                        },
                        "Password changed",
                    );
                },
                text("Change password"),
            )),
    )
}
