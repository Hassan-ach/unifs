use std::sync::Arc;

use media::ThumbnailPolicy;
use provider_api::{MimeType, StorageProvider};
use types::{AccountId, EncryptionMode};
use vfs::Tree;

use crate::error::AppError;
use crate::state::CoreState;

const OCTET_STREAM: &str = "application/octet-stream";

type AccountProvider = (AccountId, Arc<dyn StorageProvider>);

mod download;
mod local_io;
mod mutations;
mod upload;

pub(crate) use download::download_file;
pub(crate) use mutations::{create_folder, delete, move_node, rename, set_encryption_default};
pub(crate) use upload::upload_files;

fn providers(state: &CoreState) -> Result<Vec<AccountProvider>, AppError> {
    let mut providers = Vec::new();
    for (account_id, runtime) in &state.accounts {
        if runtime.record.status != types::AccountStatus::Active {
            continue;
        }
        if let Some(provider) = &runtime.provider {
            providers.push((*account_id, Arc::clone(provider)));
        }
    }
    Ok(providers)
}

fn tree(state: &CoreState) -> Result<Tree, AppError> {
    let records = state.db.nodes()?.into_iter().map(|row| row.record).collect();
    Ok(Tree::build(records)?)
}

fn encryption_default(state: &CoreState) -> Result<EncryptionMode, AppError> {
    state
        .db
        .storage_config()?
        .map(|config| config.encryption_default)
        .or_else(|| {
            state.session.as_ref().map(|session| session.state.storage_config().encryption_default)
        })
        .ok_or(AppError::VaultLocked)
}

fn video_thumbnail(
    decoder: &dyn crate::ports::VideoFrameDecoder,
    bytes: &[u8],
    policy: &ThumbnailPolicy,
) -> Option<Vec<u8>> {
    let frame = decoder.decode_frame(bytes).ok().flatten()?;
    let frame = media::RgbFrame::new(frame.width, frame.height, &frame.pixels).ok()?;
    media::render_frame_thumbnail(frame, policy).ok().map(|thumbnail| thumbnail.bytes().to_vec())
}

fn mime_of(bytes: &[u8]) -> Result<MimeType, AppError> {
    let text = media::detect_mime(bytes).unwrap_or(OCTET_STREAM);
    MimeType::from_bytes(text.as_bytes())
        .or_else(|_| MimeType::from_bytes(OCTET_STREAM.as_bytes()))
        .map_err(AppError::Provider)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeDecoder;

    impl crate::ports::VideoFrameDecoder for FakeDecoder {
        fn decode_frame(
            &self,
            _bytes: &[u8],
        ) -> Result<Option<crate::ports::DecodedVideoFrame>, AppError> {
            Ok(Some(crate::ports::DecodedVideoFrame {
                width: 2,
                height: 2,
                pixels: vec![0, 0, 0, 255, 255, 255, 127, 127, 127, 255, 0, 0],
            }))
        }
    }

    #[test]
    fn a_video_frame_decoder_produces_a_thumbnail() {
        let policy = ThumbnailPolicy::from_config(160).unwrap();
        let thumbnail = video_thumbnail(&FakeDecoder, b"video", &policy);
        assert!(thumbnail.is_some_and(|bytes| !bytes.is_empty()));
    }
}
