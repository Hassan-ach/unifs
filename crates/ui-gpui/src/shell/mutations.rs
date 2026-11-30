use super::prelude::*;
use super::{Intent, Workspace};

pub(crate) use crate::shell::mutation::{MovePicker, Mutation};

impl Workspace {
    pub(crate) fn begin_new_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.files.folder.is_none() {
            return;
        }
        self.move_picker = None;
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Folder name"));
        self.mutation =
            Some(Mutation::NewFolder { name, empty: false, failure: None, submitting: false });
        cx.notify();
    }

    pub(crate) fn begin_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        self.move_picker = None;
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Name"));
        let subscription = cx.subscribe_in(&name, window, |this, _, event, _window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.submit_mutation(cx);
            }
        });
        self._subscriptions.push(subscription);
        let initial = entry.name.clone();
        name.update(cx, |state, cx| state.set_value(initial, window, cx));
        self.mutation = Some(Mutation::Rename {
            node: entry,
            name,
            empty: false,
            failure: None,
            submitting: false,
        });
        cx.notify();
    }

    pub(crate) fn cancel_mutation(&mut self, cx: &mut Context<Self>) {
        self.mutation = None;
        cx.notify();
    }

    pub(crate) fn submit_mutation(&mut self, cx: &mut Context<Self>) {
        let Some(mutation) = self.mutation.as_ref() else {
            return;
        };
        if mutation.submitting() {
            return;
        }
        let text = mutation.name().read(cx).value().trim().to_owned();
        if text.is_empty() {
            if let Some(mutation) = self.mutation.as_mut() {
                mutation.feedback(true, None);
            }
            cx.notify();
            return;
        }
        let command = match mutation {
            Mutation::NewFolder { .. } => {
                let Some(parent_id) = self.files.folder else {
                    return;
                };
                Command::CreateFolder { parent_id, name: text }
            }
            Mutation::Rename { node, .. } => {
                Command::Rename { node_id: node.node_id, new_name: text }
            }
        };
        let intent = match mutation {
            Mutation::NewFolder { .. } => Intent::CreateFolder,
            Mutation::Rename { .. } => Intent::Rename,
        };
        if let Some(mutation) = self.mutation.as_mut() {
            mutation.begin_submitting();
        }
        self.submit(command, intent, cx);
        cx.notify();
    }

    pub(crate) fn delete_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let this = cx.entity().downgrade();
        let node_id = entry.node_id;
        let name = entry.name;
        let kind = match entry.kind {
            types::NodeKind::Folder => "folder",
            types::NodeKind::File => "file",
        };
        window.open_alert_dialog(cx, move |alert, _, _| {
            alert
                .title(format!("Delete \"{name}\"?"))
                .description(format!(
                    "This permanently deletes the {kind}. Unifs does not use a recycle bin; the provider may retain a copy, and this cannot be undone."
                ))
                .confirm()
                .ok_text("Delete")
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .on_ok({
                    let this = this.clone();
                    move |_, _, cx| {
                        let _ = this.update(cx, |this, cx| this.submit_delete(node_id, cx));
                        true
                    }
                })
        });
    }

    pub(crate) fn begin_move(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let Ok(root) = root_id() else {
            return;
        };
        self.mutation = None;
        self.move_picker = Some(MovePicker {
            node: entry,
            folder: root,
            path: vec![(root, "My files".to_owned())],
            folders: Vec::new(),
            loading: true,
            failure: None,
            submitting: false,
        });
        self.load_move_folders(cx);
    }

    pub(crate) fn cancel_move(&mut self, cx: &mut Context<Self>) {
        self.move_picker = None;
        cx.notify();
    }

    pub(crate) fn open_move_folder(
        &mut self,
        folder: types::NodeId,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let Some(picker) = self.move_picker.as_mut() else {
            return;
        };
        picker.path.push((folder, name));
        picker.folder = folder;
        self.load_move_folders(cx);
    }

    pub(crate) fn move_up(&mut self, cx: &mut Context<Self>) {
        let Some(picker) = self.move_picker.as_mut() else {
            return;
        };
        if picker.path.len() <= 1 {
            return;
        }
        picker.path.pop();
        let Some((folder, _)) = picker.path.last().cloned() else {
            return;
        };
        picker.folder = folder;
        self.load_move_folders(cx);
    }

    fn load_move_folders(&mut self, cx: &mut Context<Self>) {
        let Some(picker) = self.move_picker.as_mut() else {
            return;
        };
        let folder = picker.folder;
        let excluded = picker.node.node_id;
        picker.loading = true;
        picker.failure = None;
        picker.folders.clear();
        let bus = self.bus.clone();
        let task = cx.spawn(async move |this, cx| {
            let reply = boot::query(&bus, Query::ListFolder { parent_id: folder }).await;
            let _ = this.update(cx, |this, cx| this.apply_move_folders(reply, excluded, cx));
        });
        self.push_task(task);
        cx.notify();
    }

    fn apply_move_folders(
        &mut self,
        reply: Result<QueryResult, Failure>,
        excluded: types::NodeId,
        cx: &mut Context<Self>,
    ) {
        let Some(picker) = self.move_picker.as_mut() else {
            return;
        };
        picker.loading = false;
        match reply {
            Ok(QueryResult::FolderListing(listing)) => {
                picker.folders = listing
                    .entries
                    .into_iter()
                    .filter(|entry| {
                        entry.kind == types::NodeKind::Folder && entry.node_id != excluded
                    })
                    .collect();
                picker.failure = None;
            }
            Ok(_) => {
                picker.failure = Some(Failure::protocol(ProtocolError::QueryStreamClosed));
            }
            Err(failure) => picker.failure = Some(failure),
        }
        cx.notify();
    }

    pub(crate) fn submit_move(&mut self, cx: &mut Context<Self>) {
        let Some(picker) = self.move_picker.as_ref() else {
            return;
        };
        if picker.submitting {
            return;
        }
        let node_id = picker.node.node_id;
        let new_parent_id = picker.folder;
        if let Some(picker) = self.move_picker.as_mut() {
            picker.submitting = true;
            picker.failure = None;
        }
        self.submit(Command::Move { node_id, new_parent_id }, Intent::Move, cx);
        cx.notify();
    }

    pub(crate) fn submit_delete(&mut self, node_id: types::NodeId, cx: &mut Context<Self>) {
        self.files.failure = None;
        self.submit(Command::Delete { node_id }, Intent::Delete(node_id), cx);
    }

    pub(crate) fn selected_entry(&self) -> Option<protocol::NodeSummary> {
        let selected = self.files.selected?;
        self.files.entries.iter().find(|entry| entry.node_id == selected).cloned()
    }

    pub(crate) fn refresh_listing(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.files.query_text.clone() {
            self.run_search(text, cx);
        } else if let Some(folder) = self.files.folder {
            let path = self.files.path.clone();
            self.load_folder(folder, path, cx);
        }
    }

    pub(crate) fn render_move_picker(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        let picker = self.move_picker.as_ref()?;
        let path = picker.path.iter().map(|(_, name)| name.clone()).collect::<Vec<_>>().join(" / ");
        let mut view = v_flex()
            .gap_2()
            .p_3()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .child(Label::new(format!("Move \"{}\"", picker.node.name)).id("files-move-title"))
            .child(Label::new(path).id("files-move-path"))
            .child(
                Button::new("files-move-up")
                    .ghost()
                    .label("Up")
                    .disabled(picker.path.len() <= 1)
                    .on_click(cx.listener(|this, _, _, cx| this.move_up(cx))),
            );
        if picker.loading {
            view = view.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Spinner::new())
                    .child(Label::new("Loading folders")),
            );
        } else {
            if let Some(failure) = picker.failure.as_ref() {
                view = view
                    .child(Alert::error("files-move-error", SharedString::from(failure.message())));
            }
            let mut folders = v_flex().gap_1();
            for folder in &picker.folders {
                let node_id = folder.node_id;
                let name = folder.name.clone();
                folders = folders.child(
                    Button::new(format!("move-folder-{node_id}"))
                        .outline()
                        .label(name.clone())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_move_folder(node_id, name.clone(), cx);
                        })),
                );
            }
            if picker.folders.is_empty() {
                folders = folders.child(Label::new("No folders here.").id("files-move-empty"));
            }
            view = view.child(folders);
        }
        Some(
            view.child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("files-move-submit")
                            .primary()
                            .label("Move here")
                            .loading(picker.submitting)
                            .disabled(picker.submitting || picker.loading)
                            .on_click(cx.listener(|this, _, _, cx| this.submit_move(cx))),
                    )
                    .child(
                        Button::new("files-move-cancel")
                            .ghost()
                            .label("Cancel")
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_move(cx))),
                    ),
            )
            .into_any_element(),
        )
    }

    pub(crate) fn render_mutation_form(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        let mutation = self.mutation.as_ref()?;
        let (name, empty, submitting, failure, new_folder) = match mutation {
            Mutation::NewFolder { name, empty, failure, submitting } => {
                (name, *empty, *submitting, failure.as_ref(), true)
            }
            Mutation::Rename { name, empty, failure, submitting, .. } => {
                (name, *empty, *submitting, failure.as_ref(), false)
            }
        };
        let (field, submit, empty_label, error_alert, title) = if new_folder {
            (
                "files-new-folder-name",
                "files-new-folder-submit",
                "files-new-folder-empty",
                "files-new-folder-error",
                "New folder",
            )
        } else {
            (
                "files-rename-name",
                "files-rename-submit",
                "files-rename-empty",
                "files-rename-error",
                "Rename",
            )
        };
        let mut form = v_flex()
            .gap_2()
            .child(
                FormField::new(title).id("files-mutation-field").child(Input::new(name).id(field)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new(submit)
                            .primary()
                            .label("Save")
                            .loading(submitting)
                            .disabled(submitting)
                            .on_click(cx.listener(|this, _, _, cx| this.submit_mutation(cx))),
                    )
                    .child(
                        Button::new("files-mutation-cancel")
                            .ghost()
                            .label("Cancel")
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_mutation(cx))),
                    ),
            );
        if empty {
            form = form.child(Label::new("Enter a name.").id(empty_label));
        }
        if let Some(failure) = failure {
            form = form.child(Alert::error(error_alert, SharedString::from(failure.message())));
        }
        Some(form.into_any_element())
    }
}
