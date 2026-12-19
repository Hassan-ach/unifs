pub const THUMBNAIL_MAX_BYTES: usize = crate::serde_byte_vec::THUMBNAIL_DECODE_MAX;
pub const NAME_MAX_SCALARS: usize = 255;
pub const DISPLAY_IDENTIFIER_MAX_BYTES: usize = 320;

mod account;
mod node;
mod part;
mod snapshot;

pub use account::{AccountRecord, AccountRecordPatch};
pub use node::{MediaMetadata, NodeRecord, NodeRecordPatch};
pub use part::PartRecord;
pub use snapshot::{PendingVaultOpSummary, SnapshotPayload};
