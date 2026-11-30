use super::prelude::*;
use super::Workspace;

impl Workspace {
    pub(crate) fn ensure_files(&mut self, cx: &mut Context<Self>) {
        if !self.files_loaded {
            self.files_loaded = true;
            match root_id() {
                Ok(root) => {
                    self.files.folder = Some(root);
                    self.load_folder(root, Vec::new(), cx);
                }
                Err(_) => {
                    self.files.failure = Some(Failure::protocol(ProtocolError::QueryStreamClosed));
                }
            }
        }
    }

    pub(crate) fn load_folder(
        &mut self,
        folder: types::NodeId,
        path: Vec<(types::NodeId, String)>,
        cx: &mut Context<Self>,
    ) {
        self.files.folder = Some(folder);
        self.files.path = path;
        self.files.query_text = None;
        self.files.loading = true;
        self.files.failure = None;
        self.refresh_files_table(cx);
        let bus = self.bus.clone();
        self.files_generation = self.files_generation.wrapping_add(1);
        let generation = self.files_generation;
        let task = cx.spawn(async move |this, cx| {
            let reply = boot::query(&bus, Query::ListFolder { parent_id: folder }).await;
            let thumbs = fetch_thumbnails(&bus, &reply).await;
            let _ = this.update(cx, |this, cx| this.apply_entries(generation, reply, thumbs, cx));
        });
        self.push_task(task);
        cx.notify();
    }

    pub(crate) fn retry_files(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.files.query_text.clone() {
            self.run_search(text, cx);
        } else if let Some(folder) = self.files.folder {
            let path = self.files.path.clone();
            self.load_folder(folder, path, cx);
        }
    }

    pub(crate) fn submit_search(&mut self, cx: &mut Context<Self>) {
        let text = self.search.read(cx).value().trim().to_owned();
        if text.is_empty() {
            if let Some(folder) = self.files.folder {
                let path = self.files.path.clone();
                self.load_folder(folder, path, cx);
            }
            return;
        }
        self.run_search(text, cx);
    }

    pub(crate) fn run_search(&mut self, text: String, cx: &mut Context<Self>) {
        self.files.loading = true;
        self.files.failure = None;
        self.files.query_text = Some(text.clone());
        let bus = self.bus.clone();
        self.files_generation = self.files_generation.wrapping_add(1);
        let generation = self.files_generation;
        let task = cx.spawn(async move |this, cx| {
            let reply = boot::query(&bus, Query::Search { text, limit: None }).await;
            let thumbs = fetch_thumbnails(&bus, &reply).await;
            let _ = this.update(cx, |this, cx| this.apply_entries(generation, reply, thumbs, cx));
        });
        self.push_task(task);
        cx.notify();
    }

    pub(crate) fn apply_entries(
        &mut self,
        generation: u64,
        reply: Result<QueryResult, Failure>,
        thumbs: Vec<(types::NodeId, Vec<u8>)>,
        cx: &mut Context<Self>,
    ) {
        if generation != self.files_generation {
            return;
        }
        self.files.loading = false;
        match reply {
            Ok(QueryResult::FolderListing(listing)) => {
                self.files.entries = listing.entries;
                self.files.failure = None;
            }
            Ok(QueryResult::SearchResults(results)) => {
                self.files.entries = results.matches;
                self.files.failure = None;
            }
            Ok(_) => {
                self.files.failure = Some(Failure::protocol(ProtocolError::QueryStreamClosed));
            }
            Err(failure) => self.files.failure = Some(failure),
        }
        if let Some(selected) = self.files.selected {
            if !self.files.entries.iter().any(|entry| entry.node_id == selected) {
                self.files.selected = None;
            }
        }
        for (node_id, bytes) in thumbs {
            self.files.thumbs.insert(
                node_id,
                std::sync::Arc::new(gpui_kit::Image::from_bytes(
                    gpui_kit::ImageFormat::Jpeg,
                    bytes,
                )),
            );
        }
        self.refresh_files_table(cx);
        cx.notify();
    }

    pub(crate) fn refresh_files_table(&mut self, cx: &mut Context<Self>) {
        let entries = self.files.entries.clone();
        let thumbs = self.files.thumbs.clone();
        let flags: std::collections::HashMap<_, _> =
            self.dashboard.flagged.iter().cloned().collect();
        self.files_table.update(cx, |state, cx| {
            state.delegate_mut().set(entries, thumbs, flags);
            state.refresh(cx);
        });
    }

    pub(crate) fn on_table_event(&mut self, event: &TableEvent, cx: &mut Context<Self>) {
        match event {
            TableEvent::SelectRow(index) => {
                if let Some(entry) = self.files.entries.get(*index) {
                    self.files.selected = Some(entry.node_id);
                }
                cx.notify();
            }
            TableEvent::DoubleClickedRow(index) => self.open_file_row(*index, cx),
            _ => {}
        }
    }

    pub(crate) fn open_file_row(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.files.entries.get(index).cloned() else {
            return;
        };
        if entry.kind != types::NodeKind::Folder {
            return;
        }
        let mut path = self.files.path.clone();
        path.push((entry.node_id, entry.name));
        self.load_folder(entry.node_id, path, cx);
    }

    pub(crate) fn render_files(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        if self.file_detail.is_some() || self.detail_loading || self.detail_failure.is_some() {
            return self.render_file_detail(cx);
        }
        let trail = self.files.breadcrumbs();
        let breadcrumb_text =
            trail.iter().map(|(_, name)| name.clone()).collect::<Vec<_>>().join(" / ");
        let mut breadcrumb = Breadcrumb::new();
        for (index, (node_id, name)) in trail.iter().enumerate() {
            let prefix = trail.iter().skip(1).take(index).cloned().collect::<Vec<_>>();
            let target = *node_id;
            breadcrumb = breadcrumb.child(BreadcrumbItem::new(name.clone()).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.load_folder(target, prefix.clone(), cx);
                },
            )));
        }
        let mut view = v_flex().gap_3().p_4().size_full();
        let mut search_bar = h_flex()
            .gap_2()
            .items_center()
            .child(Input::new(&self.search).id("files-search").cleanable(true).w_56())
            .child(
                Button::new("files-search-submit")
                    .label("Search")
                    .on_click(cx.listener(|this, _, _, cx| this.submit_search(cx))),
            );
        if self.files.query_text.is_some() {
            search_bar =
                search_bar.child(Button::new("files-clear").ghost().label("Clear").on_click(
                    cx.listener(|this, _, _, cx| {
                        if let Some(folder) = this.files.folder {
                            let path = this.files.path.clone();
                            this.load_folder(folder, path, cx);
                        }
                    }),
                ));
        }
        let actions_bar = h_flex()
            .gap_2()
            .items_center()
            .child(
                Button::new("files-new-folder")
                    .label("New folder")
                    .on_click(cx.listener(|this, _, window, cx| this.begin_new_folder(window, cx))),
            )
            .child(
                Button::new("files-rename")
                    .outline()
                    .label("Rename")
                    .disabled(self.selected_entry().is_none())
                    .on_click(cx.listener(|this, _, window, cx| this.begin_rename(window, cx))),
            )
            .child(
                Button::new("files-upload")
                    .outline()
                    .label("Upload")
                    .on_click(cx.listener(|this, _, _, cx| this.begin_upload(cx))),
            )
            .child(
                Button::new("files-download")
                    .outline()
                    .label("Download")
                    .disabled(
                        self.selected_entry()
                            .is_none_or(|entry| entry.kind != types::NodeKind::File),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.begin_download(cx))),
            )
            .child(
                Button::new("files-move")
                    .outline()
                    .label("Move")
                    .disabled(self.selected_entry().is_none())
                    .on_click(cx.listener(|this, _, _, cx| this.begin_move(cx))),
            )
            .child(
                Button::new("files-delete")
                    .outline()
                    .label("Delete")
                    .disabled(self.selected_entry().is_none())
                    .on_click(cx.listener(|this, _, window, cx| this.delete_selected(window, cx))),
            )
            .child(
                Button::new("files-details")
                    .outline()
                    .label("Details")
                    .disabled(self.selected_entry().is_none())
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(entry) = this.selected_entry() {
                            this.open_file_detail(entry.node_id, cx);
                        }
                    })),
            );
        view = view
            .child(v_flex().gap_2().child(search_bar).child(actions_bar))
            .child(Label::new(breadcrumb_text).id("files-breadcrumb"));
        for operation in self.active_transfers() {
            let request_id = operation.request_id;
            view = view.child(
                h_flex()
                    .id(format!("operation-{request_id}"))
                    .test_support()
                    .gap_3()
                    .items_center()
                    .child(Label::new(operation.label.clone()))
                    .child(
                        Label::new(super::transfers::progress_text(operation.progress.as_ref()))
                            .id(format!("operation-progress-{request_id}")),
                    )
                    .child(
                        Button::new(format!("operation-cancel-{request_id}"))
                            .outline()
                            .label("Cancel")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.cancel_operation(request_id, cx);
                            })),
                    ),
            );
        }
        if let Some(notice) = self.files.notice.as_ref() {
            let notice: gpui_kit::AnyElement = if self.files.notice_error {
                div()
                    .id("files-notice")
                    .test_support()
                    .child(Alert::error("files-notice-alert", SharedString::from(notice.clone())))
                    .into_any_element()
            } else {
                Label::new(notice.clone()).id("files-notice").into_any_element()
            };
            view = view.child(notice);
        }
        if let Some(form) = self.render_mutation_form(cx) {
            view = view.child(form);
        }
        if let Some(picker) = self.render_move_picker(cx) {
            view = view.child(picker);
        }
        if let Some(form) = self.render_upload_form(cx) {
            view = view.child(form);
        }
        if let Some(node_id) = self.files.incomplete_delete {
            let name = self
                .files
                .entries
                .iter()
                .find(|entry| entry.node_id == node_id)
                .map_or_else(|| node_id.to_string(), |entry| entry.name.clone());
            view = view.child(div().id("files-delete-incomplete").test_support().child(
                Alert::warning(
                    "files-delete-incomplete-alert",
                    SharedString::from(format!(
                        "Deleting {name} may be incomplete. Refresh before retrying."
                    )),
                ),
            ));
        }
        if let Some(text) = self.files.query_text.as_ref() {
            view = view.child(Label::new(format!("Results for {text}")).id("files-search-active"));
        }
        view = view.child(breadcrumb);
        if self.files.loading {
            view = view.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Spinner::new())
                    .child(Label::new("Loading files")),
            );
        } else if let Some(failure) = self.files.failure.as_ref() {
            view = view.child(Alert::error("files-error", SharedString::from(failure.message())));
            view = view.child(
                Button::new("files-retry")
                    .outline()
                    .label("Retry")
                    .on_click(cx.listener(|this, _, _, cx| this.retry_files(cx))),
            );
        } else {
            view = view.child(DataTable::new(&self.files_table));
        }
        view = view.child(self.render_flagged_summary());
        view.into_any_element()
    }
}

async fn fetch_thumbnails(
    bus: &Bus,
    reply: &Result<QueryResult, Failure>,
) -> Vec<(types::NodeId, Vec<u8>)> {
    let entries = match reply {
        Ok(QueryResult::FolderListing(listing)) => &listing.entries,
        Ok(QueryResult::SearchResults(results)) => &results.matches,
        _ => return Vec::new(),
    };
    let mut thumbs = Vec::new();
    for entry in entries.iter().filter(|entry| entry.has_thumbnail) {
        if let Ok(QueryResult::Thumbnail(thumbnail)) =
            boot::query(bus, Query::GetThumbnail { node_id: entry.node_id }).await
        {
            if let Some(bytes) = thumbnail.image {
                thumbs.push((entry.node_id, bytes));
            }
        }
    }
    thumbs
}
