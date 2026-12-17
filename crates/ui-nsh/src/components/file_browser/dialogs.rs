use std::rc::Rc;

use nsh_core::prelude::*;
use types::NodeId;

use crate::ui::{
    confirm_dialog, prompt_dialog, ButtonVariant, ConfirmDialogProps, PromptDialogProps,
};

use super::signals::BrowserSignals;

pub fn new_folder_dialog(browser: BrowserSignals, on_create: Rc<dyn Fn()>) -> impl IntoElement {
    prompt_dialog(PromptDialogProps {
        title: "New folder".to_owned(),
        description: "Choose a name for the folder in this location.".to_owned(),
        placeholder: "Folder name".to_owned(),
        value: browser.create_name,
        confirm_label: "Create".to_owned(),
        on_confirm: on_create,
        on_cancel: Rc::new(move || browser.folder_dialog_open.set(false)),
    })
}

pub fn rename_dialog(browser: BrowserSignals, on_confirm: Rc<dyn Fn()>) -> impl IntoElement {
    let original = browser.pending_rename.get().map(|target| target.name).unwrap_or_default();
    prompt_dialog(PromptDialogProps {
        title: format!("Rename “{original}”"),
        description: "Enter the new name.".to_owned(),
        placeholder: "New name".to_owned(),
        value: browser.rename_input,
        confirm_label: "Save".to_owned(),
        on_confirm,
        on_cancel: Rc::new(move || browser.pending_rename.set(None)),
    })
}

pub fn delete_dialog(
    browser: BrowserSignals,
    perform_delete: Rc<dyn Fn(NodeId)>,
) -> impl IntoElement {
    let target = browser.pending_delete.get();
    let name = target.as_ref().map(|item| item.name.clone()).unwrap_or_default();
    let node_id = target.map(|item| item.node_id);
    confirm_dialog(ConfirmDialogProps {
        title: format!("Delete “{name}”?"),
        description: "This removes the item from the vault.".to_owned(),
        confirm_label: "Delete".to_owned(),
        confirm_variant: ButtonVariant::Destructive,
        on_confirm: Rc::new(move || {
            if let Some(node_id) = node_id {
                perform_delete(node_id);
            }
        }),
        on_cancel: Rc::new(move || browser.pending_delete.set(None)),
    })
}
