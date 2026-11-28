use unifs_provider_api::{
    CancelFlag, MimeType, ObjectInfo, ObjectName, ProviderFuture, ProviderObjectId, StorageProvider,
};

pub fn upload_object<'a>(
    provider: &'a dyn StorageProvider,
    location_id: &'a ProviderObjectId,
    name: &'a ObjectName,
    bytes: &'a [u8],
    mime: &'a MimeType,
    cancel: &'a CancelFlag,
) -> ProviderFuture<'a, ObjectInfo> {
    Box::pin(async move {
        let total = bytes.len() as u64;
        let mut session = provider.begin_upload(location_id, name, total, mime).await?;
        if total > 0 {
            session.send_piece(0, bytes, cancel).await?;
        }
        session.finish().await
    })
}
