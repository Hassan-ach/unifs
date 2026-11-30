use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::component::table::{Column, TableDelegate, TableState};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, IconName, Sizable as _};
use gpui_kit::{
    div, img, px, App, Context, Image, ImageSource, InteractiveElement as _, IntoElement,
    ParentElement, SharedString, Stateful, Styled, Window,
};
use protocol::{FlagReason, NodeSummary};
use types::{EncryptionMode, NodeId, NodeKind, NodeStatus};

use crate::dashboard::format_bytes;
use crate::state::Failure;

pub fn root_id() -> Result<NodeId, types::Error> {
    NodeId::parse_str("00000000-0000-0000-0000-000000000000")
}

#[derive(Default)]
pub struct Files {
    pub folder: Option<NodeId>,
    pub path: Vec<(NodeId, String)>,
    pub entries: Vec<NodeSummary>,
    pub thumbs: HashMap<NodeId, Arc<Image>>,
    pub failure: Option<Failure>,
    pub loading: bool,
    pub query_text: Option<String>,
    pub selected: Option<NodeId>,
    pub notice: Option<String>,
    pub notice_error: bool,
    pub incomplete_delete: Option<NodeId>,
}

impl Files {
    pub fn breadcrumbs(&self) -> Vec<(NodeId, String)> {
        let mut trail =
            self.folder.map(|root| vec![(root, "My files".to_owned())]).unwrap_or_default();
        trail.extend(self.path.iter().cloned());
        trail
    }
}

pub struct FilesDelegate {
    entries: Vec<NodeSummary>,
    thumbs: HashMap<NodeId, Arc<Image>>,
    flags: HashMap<NodeId, FlagReason>,
}

impl FilesDelegate {
    pub fn new() -> Self {
        Self { entries: Vec::new(), thumbs: HashMap::new(), flags: HashMap::new() }
    }

    pub fn set(
        &mut self,
        entries: Vec<NodeSummary>,
        thumbs: HashMap<NodeId, Arc<Image>>,
        flags: HashMap<NodeId, FlagReason>,
    ) {
        self.entries = entries;
        self.thumbs = thumbs;
        self.flags = flags;
    }

    fn entry(&self, row_ix: usize) -> Option<&NodeSummary> {
        self.entries.get(row_ix)
    }
}

impl Default for FilesDelegate {
    fn default() -> Self {
        Self::new()
    }
}

impl TableDelegate for FilesDelegate {
    fn columns_count(&self, _cx: &App) -> usize {
        5
    }

    fn rows_count(&self, _cx: &App) -> usize {
        self.entries.len()
    }

    fn column(&self, col_ix: usize, _cx: &App) -> Column {
        match col_ix {
            0 => Column::new("name", "Name").width(px(320.)),
            1 => Column::new("size", "Size").text_right().width(px(110.)),
            2 => Column::new("protection", "Protection").width(px(120.)),
            3 => Column::new("split", "Split").width(px(80.)),
            _ => Column::new("integrity", "Integrity").width(px(110.)),
        }
    }

    fn render_tr(
        &mut self,
        row_ix: usize,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) -> Stateful<gpui_kit::Div> {
        let id = self.entry(row_ix).map_or_else(
            || format!("file-row-{row_ix}"),
            |entry| format!("file-row-{}", entry.node_id),
        );
        div().id(id)
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let Some(entry) = self.entries.get(row_ix).cloned() else {
            return div().into_any_element();
        };
        match col_ix {
            0 => {
                let icon = match entry.kind {
                    NodeKind::Folder => IconName::FolderClosed,
                    NodeKind::File => IconName::FileText,
                };
                let leading: gpui_kit::AnyElement = match self.thumbs.get(&entry.node_id) {
                    Some(image) => {
                        img(ImageSource::Image(Arc::clone(image))).size_4().into_any_element()
                    }
                    None => Icon::new(icon).small().into_any_element(),
                };
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(leading)
                    .child(SharedString::from(entry.name.clone()))
                    .into_any_element()
            }
            1 => SharedString::from(entry.size_bytes.map_or_else(|| "-".to_owned(), format_bytes))
                .into_any_element(),
            2 => {
                let (label, tag) = match entry.encryption_mode {
                    Some(EncryptionMode::Encrypted) => ("Encrypted", Tag::secondary()),
                    Some(EncryptionMode::Plain) => ("Plain", Tag::new().outline()),
                    None => ("-", Tag::new().outline()),
                };
                tag.child(label).into_any_element()
            }
            3 => {
                if entry.part_count > 1 {
                    Tag::new()
                        .outline()
                        .child(SharedString::from(format!("{} parts", entry.part_count)))
                        .into_any_element()
                } else {
                    div().into_any_element()
                }
            }
            _ => {
                let flagged =
                    entry.status == NodeStatus::Flagged || self.flags.contains_key(&entry.node_id);
                if flagged {
                    Tag::danger().child("Flagged").into_any_element()
                } else {
                    Tag::new()
                        .outline()
                        .child("OK")
                        .text_color(cx.theme().muted_foreground)
                        .into_any_element()
                }
            }
        }
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, _cx: &App) -> Option<SharedString> {
        let entry = self.entries.get(row_ix)?;
        Some(match col_ix {
            0 => SharedString::from(entry.name.clone()),
            1 => SharedString::from(entry.size_bytes.map_or_else(|| "-".to_owned(), format_bytes)),
            2 => SharedString::from(match entry.encryption_mode {
                Some(EncryptionMode::Encrypted) => "Encrypted",
                Some(EncryptionMode::Plain) => "Plain",
                None => "-",
            }),
            3 => SharedString::from(if entry.part_count > 1 {
                format!("{} parts", entry.part_count)
            } else {
                "Single part".to_owned()
            }),
            _ => {
                if entry.status == NodeStatus::Flagged {
                    SharedString::from("Flagged")
                } else {
                    SharedString::from("OK")
                }
            }
        })
    }

    fn render_empty(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .text_color(cx.theme().muted_foreground)
            .child(SharedString::from("This folder is empty."))
    }
}
