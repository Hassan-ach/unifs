use nsh_core::prelude::*;
use protocol::Command;
use types::EncryptionMode;

use crate::ui::{section, segmented_group, segmented_option};

use super::SettingsContext;

pub fn uploads_section(context: SettingsContext) -> impl IntoElement {
    let encryption = context.encryption;
    let busy = context.busy;
    let run = context.run_simple_command();
    section(
        "New uploads",
        "Default for files added from this device.",
        view().flex_col().gap_2().child(
            segmented_group()
                .child(segmented_option(
                    encryption,
                    EncryptionMode::Encrypted,
                    "Encrypted",
                    move || busy.get(),
                    {
                        let run = run.clone();
                        move || {
                            encryption.set(EncryptionMode::Encrypted);
                            run(
                                Command::SetEncryptionDefault { mode: EncryptionMode::Encrypted },
                                "New uploads will be encrypted",
                            )
                        }
                    },
                ))
                .child(segmented_option(
                    encryption,
                    EncryptionMode::Plain,
                    "Plain",
                    move || busy.get(),
                    {
                        let run = run.clone();
                        move || {
                            encryption.set(EncryptionMode::Plain);
                            run(
                                Command::SetEncryptionDefault { mode: EncryptionMode::Plain },
                                "New uploads will be stored as plain files",
                            )
                        }
                    },
                )),
        ),
    )
}
