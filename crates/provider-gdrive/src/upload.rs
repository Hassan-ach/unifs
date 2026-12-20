use std::sync::Arc;

use provider_api::{
    confirmed_offset_accepted, piece_accepted, CancelFlag, Error, ObjectInfo, ProviderFuture,
    UploadSession, UploadToken,
};
use reqwest::Client;

use crate::auth::Auth;
use crate::body::read_text;
use crate::config::GDRIVE_PIECE_ALIGNMENT;
use crate::drive::{DriveFile, FILE_FIELDS};
use crate::error_map::is_rate_limit_reason;
use crate::error_map::{
    map_drive_error_with_retry, map_network_error, retry_after_from, DriveOperation,
};
use crate::range::parse_308_range;
use crate::rate_limit::UploadRateLimiter;
use crate::session_token::SessionToken;

enum UploadStatus {
    InProgress(u64),
    Complete(DriveFile),
}

pub(crate) struct GDriveUploadSession {
    auth: Arc<Auth>,
    http: Client,
    token: SessionToken,
    offset: u64,
    completion: Option<DriveFile>,
    rate_limit: Arc<UploadRateLimiter>,
    api_base_url: String,
}

impl GDriveUploadSession {
    pub(crate) fn new(
        auth: Arc<Auth>,
        http: Client,
        token: SessionToken,
        rate_limit: Arc<UploadRateLimiter>,
        api_base_url: String,
    ) -> Self {
        Self { auth, http, token, offset: 0, completion: None, rate_limit, api_base_url }
    }

    async fn completed_object_info(&self, file: DriveFile) -> Result<ObjectInfo, Error> {
        let info = if file.has_complete_metadata() {
            file.object_info()?
        } else {
            self.fetch_object_info(file.id()).await?
        };
        if info.size != self.total_size() {
            return Err(Error::transient());
        }
        Ok(info)
    }

    async fn fetch_object_info(&self, object_id: &str) -> Result<ObjectInfo, Error> {
        let encoded: String = url::form_urlencoded::byte_serialize(object_id.as_bytes()).collect();
        let url = format!(
            "{}/drive/v3/files/{encoded}?fields={FILE_FIELDS}",
            self.api_base_url.trim_end_matches('/')
        );
        let response = self.auth.execute(|token| self.http.get(&url).bearer_auth(token)).await?;
        let status = response.status().as_u16();
        let retry_after = retry_after_from(&response);
        let body = read_text(response).await?;
        if status == 404 {
            return Err(Error::transient());
        }
        if !(200..300).contains(&status) {
            return Err(map_drive_error_with_retry(
                status,
                retry_after,
                &body,
                DriveOperation::Upload,
            ));
        }
        let file: DriveFile = serde_json::from_str(&body).map_err(|_| Error::internal())?;
        file.object_info()
    }

    fn total_size(&self) -> u64 {
        self.token.total_size()
    }

    pub(crate) async fn resume(mut self) -> Result<Self, Error> {
        match self.status().await? {
            UploadStatus::InProgress(offset) => self.offset = offset,
            UploadStatus::Complete(file) => {
                self.offset = self.total_size();
                self.completion = Some(file);
            }
        }
        Ok(self)
    }

    async fn status(&self) -> Result<UploadStatus, Error> {
        let uri = self.token.session_uri();
        let response = self
            .auth
            .execute(|token| {
                self.http
                    .put(uri)
                    .bearer_auth(token)
                    .header("Content-Length", "0")
                    .header("Content-Range", "bytes */*")
            })
            .await?;
        self.classify_status(response, false).await
    }

    async fn classify_status(
        &self,
        response: reqwest::Response,
        counts_as_upload: bool,
    ) -> Result<UploadStatus, Error> {
        let status = response.status().as_u16();
        let retry_after = retry_after_from(&response);
        let range = response
            .headers()
            .get("range")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = read_text(response).await?;
        if counts_as_upload && status == 403 && is_rate_limit_reason(&body) {
            return Err(self.rate_limit.rate_limited_error()?);
        }
        match status {
            308 => {
                let offset = parse_308_range(range.as_deref(), self.total_size())?;
                confirmed_offset_accepted(GDRIVE_PIECE_ALIGNMENT, self.total_size(), offset)?;
                if counts_as_upload {
                    self.rate_limit.success()?;
                }
                Ok(UploadStatus::InProgress(offset))
            }
            200 | 201 => {
                let file: DriveFile = serde_json::from_str(&body).map_err(|_| Error::internal())?;
                if counts_as_upload {
                    self.rate_limit.success()?;
                }
                Ok(UploadStatus::Complete(file))
            }
            _ => {
                Err(map_drive_error_with_retry(status, retry_after, &body, DriveOperation::Session))
            }
        }
    }

    async fn finalize(&self) -> Result<DriveFile, Error> {
        let uri = self.token.session_uri();
        let content_range = if self.total_size() == 0 {
            None
        } else {
            Some(format!("bytes */{}", self.total_size()))
        };
        let response = self
            .auth
            .execute(|token| {
                let request = self.http.put(uri).bearer_auth(token).header("Content-Length", "0");
                match content_range.as_deref() {
                    Some(value) => request.header("Content-Range", value),
                    None => request,
                }
                .body(Vec::<u8>::new())
            })
            .await?;
        let status = response.status().as_u16();
        let retry_after = retry_after_from(&response);
        let body = read_text(response).await?;
        if status == 403 && is_rate_limit_reason(&body) {
            return Err(self.rate_limit.rate_limited_error()?);
        }
        if !(200..300).contains(&status) {
            return Err(map_drive_error_with_retry(
                status,
                retry_after,
                &body,
                DriveOperation::Session,
            ));
        }
        self.rate_limit.success()?;
        serde_json::from_str(&body).map_err(|_| Error::internal())
    }
}

impl UploadSession for GDriveUploadSession {
    fn token(&self) -> &UploadToken {
        self.token.as_upload_token()
    }

    fn confirmed_offset(&self) -> ProviderFuture<'_, u64> {
        Box::pin(async move {
            if self.completion.is_some() {
                return Ok(self.total_size());
            }
            match self.status().await? {
                UploadStatus::InProgress(offset) => Ok(offset),
                UploadStatus::Complete(_) => Ok(self.total_size()),
            }
        })
    }

    fn send_piece<'a>(
        &'a mut self,
        offset: u64,
        piece: &'a [u8],
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, u64> {
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(Error::cancelled());
            }
            if offset != self.offset {
                return Err(Error::upload_offset_mismatch(self.offset, offset));
            }
            let piece_length = u64::try_from(piece.len()).map_err(|_| Error::internal())?;
            piece_accepted(GDRIVE_PIECE_ALIGNMENT, self.total_size(), offset, piece_length)?;
            let end = offset.checked_add(piece_length).ok_or_else(|| {
                Error::piece_rule(
                    "overflow",
                    GDRIVE_PIECE_ALIGNMENT,
                    self.total_size(),
                    offset,
                    piece_length,
                )
            })?;
            let content_range =
                format!("bytes {offset}-{}/{total}", end - 1, total = self.total_size());
            let uri = self.token.session_uri();
            let token = self.auth.access_token().await?;
            let response = self
                .http
                .put(uri)
                .bearer_auth(token.as_str())
                .header("Content-Range", content_range)
                .body(piece.to_vec())
                .send()
                .await
                .map_err(|_| map_network_error(DriveOperation::Session))?;
            if response.status().as_u16() == 401 {
                self.auth.refresh_after_unauthorized(token.as_str()).await?;
                return Err(Error::transient());
            }
            let status = match self.classify_status(response, true).await {
                Ok(status) => status,
                Err(error) if error.code() == "provider.upload.confirmed_offset" => {
                    return Err(Error::transient());
                }
                Err(error) => return Err(error),
            };
            match status {
                UploadStatus::InProgress(new_offset) => {
                    self.offset = new_offset;
                    if new_offset != end {
                        return Err(Error::transient());
                    }
                    Ok(new_offset)
                }
                UploadStatus::Complete(file) => {
                    self.offset = self.total_size();
                    self.completion = Some(file);
                    Ok(self.total_size())
                }
            }
        })
    }

    fn finish(self: Box<Self>) -> ProviderFuture<'static, ObjectInfo> {
        Box::pin(async move {
            let session = *self;
            if let Some(file) = &session.completion {
                return session.completed_object_info(file.clone()).await;
            }
            if session.offset == session.total_size() {
                let file = session.finalize().await?;
                return session.completed_object_info(file).await;
            }
            match session.status().await? {
                UploadStatus::Complete(file) => session.completed_object_info(file).await,
                UploadStatus::InProgress(offset) => {
                    if offset != session.total_size() {
                        return Err(Error::upload_incomplete(offset, session.total_size()));
                    }
                    let file = session.finalize().await?;
                    session.completed_object_info(file).await
                }
            }
        })
    }

    fn abort(self: Box<Self>) -> ProviderFuture<'static, ()> {
        Box::pin(async move {
            let session = *self;
            if session.completion.is_some() {
                return Ok(());
            }
            let uri = session.token.session_uri();
            let response =
                session.auth.execute(|token| session.http.delete(uri).bearer_auth(token)).await?;
            let status = response.status().as_u16();
            let retry_after = retry_after_from(&response);
            let body = read_text(response).await?;
            match status {
                200..=299 | 404 | 410 => Ok(()),
                _ => Err(map_drive_error_with_retry(
                    status,
                    retry_after,
                    &body,
                    DriveOperation::Session,
                )),
            }
        })
    }
}
