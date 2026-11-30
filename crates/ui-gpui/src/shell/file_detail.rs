use std::sync::Arc;

use super::prelude::*;
use super::Workspace;

impl Workspace {
    pub(crate) fn open_file_detail(&mut self, node_id: types::NodeId, cx: &mut Context<Self>) {
        self.detail_loading = true;
        self.detail_failure = None;
        self.file_detail = None;
        let bus = self.bus.clone();
        let generation = self.data_generation;
        let task = cx.spawn(async move |this, cx| {
            let reply = boot::query(&bus, Query::GetFile { file_id: node_id }).await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.data_generation {
                    return;
                }
                this.detail_loading = false;
                match reply {
                    Ok(QueryResult::File(detail)) => this.file_detail = Some(detail),
                    Ok(_) => {
                        this.detail_failure =
                            Some(Failure::protocol(ProtocolError::QueryStreamClosed));
                    }
                    Err(failure) => this.detail_failure = Some(failure),
                }
                cx.notify();
            });
        });
        self.push_task(task);
        cx.notify();
    }

    pub(crate) fn close_file_detail(&mut self, cx: &mut Context<Self>) {
        self.file_detail = None;
        self.detail_loading = false;
        self.detail_failure = None;
        cx.notify();
    }

    pub(crate) fn render_file_detail(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let mut view = v_flex().gap_4().p_6().child(
            h_flex()
                .justify_between()
                .items_center()
                .child(Label::new("File details").id("file-detail-title"))
                .child(
                    Button::new("file-detail-back")
                        .outline()
                        .label("Back to Drive")
                        .on_click(cx.listener(|this, _, _, cx| this.close_file_detail(cx))),
                ),
        );
        if let Some(failure) = self.detail_failure.as_ref() {
            view = view
                .child(Alert::error("file-detail-error", SharedString::from(failure.message())));
            return view.into_any_element();
        }
        if self.detail_loading {
            return view
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(Spinner::new())
                        .child(Label::new("Loading details")),
                )
                .into_any_element();
        }
        let Some(detail) = self.file_detail.as_ref() else {
            return view.into_any_element();
        };
        let node = &detail.node;
        let kind = match node.kind {
            types::NodeKind::Folder => "Folder",
            types::NodeKind::File => "File",
        };
        let size = node.size_bytes.map_or_else(|| "-".to_owned(), crate::dashboard::format_bytes);
        let protection = match node.encryption_mode {
            Some(EncryptionMode::Encrypted) => "Encrypted",
            Some(EncryptionMode::Plain) => "Plain",
            None => "-",
        };
        let status = format!("{:?}", node.status);
        let mut list = gpui_kit::component::description_list::DescriptionList::new()
            .columns(1)
            .item("Name", SharedString::from(node.name.clone()), 1)
            .item("Kind", SharedString::from(kind), 1)
            .item("Size", SharedString::from(size), 1)
            .item("Protection", SharedString::from(protection), 1)
            .item("Parts", SharedString::from(node.part_count.to_string()), 1)
            .item("Status", SharedString::from(status), 1)
            .item("Named id", SharedString::from(node.node_id.to_string()), 1);
        if let Some(mime) = detail.mime_type.as_ref() {
            list = list.item("MIME type", SharedString::from(mime.clone()), 1);
        }
        if let Some(version) = detail.key_version {
            list = list.item("Key version", SharedString::from(version.0.to_string()), 1);
        }
        if let Some(reason) = detail.flagged_reason {
            list = list.item(
                "Flagged reason",
                SharedString::from(crate::dashboard::flag_label(reason)),
                1,
            );
        }
        let name_value = Label::new(node.name.clone()).id("file-detail-name");
        view = view.child(name_value).child(list);
        if let Some(image) = self.files.thumbs.get(&node.node_id) {
            view = view.child(
                gpui_kit::img(gpui_kit::ImageSource::Image(Arc::clone(image)))
                    .id("file-detail-thumbnail")
                    .size_16(),
            );
        }
        view.into_any_element()
    }
}
