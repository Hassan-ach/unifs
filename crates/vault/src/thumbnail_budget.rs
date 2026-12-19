use types::{ChangeRecordHeader, NodeId, SnapshotPayload, VaultOp};

pub const INLINE_THUMBNAIL_BUDGET_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ThumbnailBudgetReport {
    pub(crate) kept: usize,
    pub(crate) omitted: usize,
    pub(crate) kept_bytes: usize,
    pub(crate) omitted_bytes: usize,
}

impl ThumbnailBudgetReport {
    pub(crate) fn warn(&self, object: &str, budget: usize) {
        if self.omitted == 0 {
            return;
        }
        eprintln!(
            "warning: {object} inline thumbnails exceed the {budget}-byte budget: kept {} ({} bytes), omitted {} ({} bytes)",
            self.kept, self.kept_bytes, self.omitted, self.omitted_bytes
        );
    }
}

pub fn snapshot_inline_thumbnail_bytes(snapshot: &SnapshotPayload) -> usize {
    snapshot.nodes.iter().filter_map(|node| node.inline_thumbnail.as_ref()).map(Vec::len).sum()
}

pub fn change_record_inline_thumbnail_bytes(record: &ChangeRecordHeader) -> usize {
    record.operations.iter().filter_map(operation_inline_thumbnail).map(<[u8]>::len).sum()
}

fn operation_inline_thumbnail(operation: &VaultOp) -> Option<&[u8]> {
    match operation {
        VaultOp::NodeCreated { record } => record.inline_thumbnail.as_deref(),
        VaultOp::NodeUpdated { patch, .. } => {
            patch.inline_thumbnail.as_ref().and_then(|thumbnail| thumbnail.as_deref())
        }
        VaultOp::ThumbnailSet { inline_thumbnail, .. } => inline_thumbnail.as_deref(),
        _ => None,
    }
}

fn keep(length: usize, used: &mut usize, budget: usize) -> bool {
    match used.checked_add(length) {
        Some(next) if next <= budget => {
            *used = next;
            true
        }
        _ => false,
    }
}

pub(crate) fn budget_snapshot(
    snapshot: &mut SnapshotPayload,
    budget: usize,
) -> ThumbnailBudgetReport {
    let mut order: Vec<(NodeId, usize)> =
        snapshot.nodes.iter().enumerate().map(|(index, node)| (node.node_id, index)).collect();
    order.sort_by_key(|(node_id, _)| *node_id);
    let mut report = ThumbnailBudgetReport::default();
    let mut used = 0usize;
    let mut full = false;
    for (_, index) in order {
        let Some(node) = snapshot.nodes.get_mut(index) else {
            continue;
        };
        let Some(length) = node.inline_thumbnail.as_ref().map(Vec::len) else {
            continue;
        };
        if !full && keep(length, &mut used, budget) {
            report.kept += 1;
            report.kept_bytes += length;
        } else {
            full = true;
            report.omitted += 1;
            report.omitted_bytes += length;
            node.inline_thumbnail = None;
        }
    }
    report
}

pub(crate) fn budget_change_record(
    record: &mut ChangeRecordHeader,
    budget: usize,
) -> ThumbnailBudgetReport {
    let mut report = ThumbnailBudgetReport::default();
    let mut used = 0usize;
    let mut full = false;
    let operations = core::mem::take(&mut record.operations);
    let mut kept = Vec::with_capacity(operations.len());
    let mut fallback = None;
    for mut operation in operations {
        let Some(length) = operation_inline_thumbnail(&operation).map(<[u8]>::len) else {
            kept.push(operation);
            continue;
        };
        if !full && keep(length, &mut used, budget) {
            report.kept += 1;
            report.kept_bytes += length;
            kept.push(operation);
            continue;
        }
        full = true;
        report.omitted += 1;
        report.omitted_bytes += length;
        if fallback.is_none() {
            fallback = Some((operation.clone(), length));
        }
        match &mut operation {
            VaultOp::NodeCreated { record } => {
                record.inline_thumbnail = None;
                kept.push(operation);
            }
            VaultOp::NodeUpdated { patch, .. } => {
                patch.inline_thumbnail = None;
                if patch.has_change() {
                    kept.push(operation);
                }
            }
            VaultOp::ThumbnailSet { .. } => {}
            _ => kept.push(operation),
        }
    }
    if kept.is_empty() {
        if let Some((operation, length)) = fallback {
            report.kept += 1;
            report.kept_bytes += length;
            report.omitted -= 1;
            report.omitted_bytes -= length;
            kept.push(operation);
        }
    }
    record.operations = kept;
    report
}
