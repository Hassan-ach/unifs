use reqwest::Response;
use unifs_provider_api::Error;

pub(crate) const MAX_BODY_BYTES: usize = 1_048_576;

pub(crate) async fn read_text(mut response: Response) -> Result<String, Error> {
    if response.content_length().is_some_and(|length| length > MAX_BODY_BYTES as u64) {
        return Err(Error::transient());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Error::transient())? {
        if body.len().saturating_add(chunk.len()) > MAX_BODY_BYTES {
            return Err(Error::transient());
        }
        body.extend_from_slice(&chunk);
    }
    String::from_utf8(body).map_err(|_| Error::internal())
}
