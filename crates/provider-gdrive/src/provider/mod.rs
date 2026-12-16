use std::collections::HashSet;
use std::sync::Arc;

use provider_api::{
    download_plan, AccountInfo, ByteRange, CancelFlag, Capabilities, DownloadBody, DownloadPlan,
    Error, ListPage, LocationKind, MimeType, ObjectInfo, ObjectName, PageRequest,
    ProviderChecksumAlg, ProviderFuture, ProviderObjectId, StorageProvider, UploadSession,
    UploadToken, PAGE_TOKEN_MAX_LEN,
};
use reqwest::Client;

use crate::auth::Auth;
use crate::body::read_text;
use crate::config::{GDriveConfig, GDRIVE_PIECE_ALIGNMENT};
use crate::display::pick_display_identifier;
use crate::download::GDriveDownloadBody;
use crate::drive::FILE_FIELDS;
use crate::error_map::{map_drive_error_with_retry, retry_after_from, DriveOperation};
use crate::q::{q_escape_name_eq, q_escape_parent};
use crate::quota::map_quota;
use crate::rate_limit::UploadRateLimiter;
use crate::session_token::SessionToken;
use crate::upload::GDriveUploadSession;

const FIND_PAGE_LIMIT: u32 = 10_000;

pub(crate) struct GDriveProvider {
    auth: Arc<Auth>,
    config: GDriveConfig,
    http: Client,
    rate_limit: Arc<UploadRateLimiter>,
}

mod http;

use http::{checked_body, content_range_start, sort_find_infos};

impl StorageProvider for GDriveProvider {
    fn capabilities(&self) -> Result<Capabilities, Error> {
        self.auth.require_access()?;
        Ok(Capabilities {
            piece_alignment: GDRIVE_PIECE_ALIGNMENT,
            checksum_algorithm: ProviderChecksumAlg::Md5,
            range_reads: true,
        })
    }

    fn account_info(&self) -> ProviderFuture<'_, AccountInfo> {
        let url = self.config.api_url(
            "/drive/v3/about?fields=storageQuota,user(emailAddress,displayName,permissionId)",
        );
        Box::pin(async move {
            let response =
                self.auth.execute(|token| self.http.get(&url).bearer_auth(token)).await?;
            let body = checked_body(response, DriveOperation::Other).await?;
            let value: serde_json::Value =
                serde_json::from_str(&body).map_err(|_| Error::internal())?;
            let user = value.get("user").ok_or_else(Error::internal)?;
            let display_identifier = pick_display_identifier(user)?;
            Ok(AccountInfo { display_identifier, quota: map_quota(value.get("storageQuota")) })
        })
    }

    fn ensure_location(&self, kind: LocationKind) -> ProviderFuture<'_, ProviderObjectId> {
        let root_name = self.config.folders.root.clone();
        let kind_name = match kind {
            LocationKind::Data => self.config.folders.data.clone(),
            LocationKind::Vault => self.config.folders.vault.clone(),
            LocationKind::Recovery => self.config.folders.recovery.clone(),
        };
        Box::pin(async move {
            let root = self.ensure_named("root", &root_name).await.map_err(|error| {
                tracing::warn!(
                    folder_name = %root_name,
                    code = error.code(),
                    "ensure_location.root_folder_failed"
                );
                error
            })?;
            self.ensure_named(root.as_str(), &kind_name).await.map_err(|error| {
                tracing::warn!(
                    folder_name = %kind_name,
                    parent = root.as_str(),
                    code = error.code(),
                    "ensure_location.kind_folder_failed"
                );
                error
            })
        })
    }

    fn begin_upload<'a>(
        &'a self,
        location_id: &'a ProviderObjectId,
        name: &'a ObjectName,
        total_size: u64,
        mime: &'a MimeType,
    ) -> ProviderFuture<'a, Box<dyn UploadSession>> {
        let location = location_id.as_str().to_owned();
        let name = match std::str::from_utf8(name.as_bytes()) {
            Ok(text) => text.to_owned(),
            Err(_) => return Box::pin(async { Err(Error::object_name_invalid()) }),
        };
        let mime = match std::str::from_utf8(mime.as_bytes()) {
            Ok(text) => text.to_owned(),
            Err(_) => return Box::pin(async { Err(Error::mime_type_invalid()) }),
        };
        Box::pin(async move {
            provider_api::validate_object_name(name.as_bytes())?;
            provider_api::validate_mime_type(mime.as_bytes())?;
            let url = self.config.api_url(&format!(
                "/upload/drive/v3/files?uploadType=resumable&fields={FILE_FIELDS}"
            ));
            let metadata = serde_json::json!({
                "name": name,
                "mimeType": mime,
                "parents": [location]
            });
            let content_length = total_size.to_string();
            let response = self
                .auth
                .execute(|token| {
                    self.http
                        .post(&url)
                        .bearer_auth(token)
                        .header("X-Upload-Content-Type", mime.as_str())
                        .header("X-Upload-Content-Length", content_length.as_str())
                        .json(&metadata)
                })
                .await?;
            let status = response.status().as_u16();
            let retry_after = retry_after_from(&response);
            let location_header = response
                .headers()
                .get("location")
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            let body = read_text(response).await?;
            if status == 403 && crate::error_map::is_rate_limit_reason(&body) {
                return Err(self.rate_limit.rate_limited_error()?);
            }
            if !(200..300).contains(&status) {
                return Err(map_drive_error_with_retry(
                    status,
                    retry_after,
                    &body,
                    DriveOperation::UploadStart,
                ));
            }
            self.rate_limit.success()?;
            let session_uri = location_header.ok_or_else(Error::internal)?;
            if !self.session_uri_allowed(&session_uri) {
                return Err(Error::upload_session_missing());
            }
            let token = SessionToken::encode(&session_uri, total_size)?;
            Ok(Box::new(GDriveUploadSession::new(
                Arc::clone(&self.auth),
                self.http.clone(),
                token,
                Arc::clone(&self.rate_limit),
                self.config.api_base_url.clone(),
            )) as Box<dyn UploadSession>)
        })
    }

    fn resume_upload(&self, token: &UploadToken) -> ProviderFuture<'_, Box<dyn UploadSession>> {
        let bytes = zeroize::Zeroizing::new(token.bytes().to_vec());
        Box::pin(async move {
            let token = SessionToken::decode(bytes.as_slice())?;
            if !self.session_uri_allowed(token.session_uri()) {
                return Err(Error::upload_session_missing());
            }
            let session = GDriveUploadSession::new(
                Arc::clone(&self.auth),
                self.http.clone(),
                token,
                Arc::clone(&self.rate_limit),
                self.config.api_base_url.clone(),
            )
            .resume()
            .await?;
            Ok(Box::new(session) as Box<dyn UploadSession>)
        })
    }

    fn open_download(
        &self,
        object_id: &ProviderObjectId,
        range: Option<ByteRange>,
    ) -> ProviderFuture<'_, Box<dyn DownloadBody>> {
        let object = object_id.as_str().to_owned();
        Box::pin(async move {
            let file = self.fetch_file(&object, DriveOperation::Download).await?;
            if file.is_trashed() {
                return Err(Error::download_not_found());
            }
            let info = file.object_info()?;
            let capabilities = self.capabilities()?;
            let plan = download_plan(&capabilities, info.size, range)?;
            let (start, max_len) = match plan {
                DownloadPlan::Empty => {
                    return Ok(Box::new(GDriveDownloadBody::empty()) as Box<dyn DownloadBody>)
                }
                DownloadPlan::Window { start, max_len } => (start, max_len),
            };
            if max_len == 0 {
                return Ok(Box::new(GDriveDownloadBody::empty()) as Box<dyn DownloadBody>);
            }
            let window_len = max_len.min(info.size - start);
            let last = start + window_len - 1;
            let encoded: String = url::form_urlencoded::byte_serialize(object.as_bytes()).collect();
            let url = self.config.api_url(&format!("/drive/v3/files/{encoded}?alt=media"));
            let response = self
                .auth
                .execute(|token| {
                    let request = self.http.get(&url).bearer_auth(token);
                    match range {
                        Some(_) => request.header("Range", format!("bytes={start}-{last}")),
                        None => request,
                    }
                })
                .await?;
            let status = response.status().as_u16();
            if !(200..300).contains(&status) {
                let retry_after = retry_after_from(&response);
                let body = read_text(response).await?;
                return Err(map_drive_error_with_retry(
                    status,
                    retry_after,
                    &body,
                    DriveOperation::Download,
                ));
            }
            if status == 206 {
                let actual_start = response
                    .headers()
                    .get("content-range")
                    .and_then(|value| value.to_str().ok())
                    .and_then(content_range_start);
                if actual_start != Some(start) {
                    return Err(Error::transient());
                }
            }
            let skip = if status == 200 { start } else { 0 };
            let remaining = window_len;
            Ok(Box::new(GDriveDownloadBody::new(response, skip, remaining))
                as Box<dyn DownloadBody>)
        })
    }

    fn stat(&self, object_id: &ProviderObjectId) -> ProviderFuture<'_, ObjectInfo> {
        let object = object_id.as_str().to_owned();
        Box::pin(async move {
            let file = self.fetch_file(&object, DriveOperation::Stat).await?;
            let file = if file.is_trashed() {
                self.untrash(&file).await?;
                self.fetch_file(&object, DriveOperation::Stat).await?
            } else {
                file
            };
            file.object_info()
        })
    }

    fn find_by_name(
        &self,
        location_id: &ProviderObjectId,
        name: &ObjectName,
    ) -> ProviderFuture<'_, Vec<ObjectInfo>> {
        let location = location_id.as_str().to_owned();
        let name = match std::str::from_utf8(name.as_bytes()) {
            Ok(text) => text.to_owned(),
            Err(_) => return Box::pin(async { Err(Error::object_name_invalid()) }),
        };
        Box::pin(async move {
            provider_api::validate_object_name(name.as_bytes())?;
            self.verify_folder(&location).await?;
            let q = q_escape_name_eq(&name, &location);
            let mut page_token = None;
            let mut seen_tokens = HashSet::new();
            let mut pages = 0_u32;
            let mut files = Vec::new();
            loop {
                pages = pages.saturating_add(1);
                if pages > FIND_PAGE_LIMIT {
                    return Err(Error::internal());
                }
                let (page, next) =
                    self.list_files(&q, page_token.as_deref(), 1000).await?.into_parts();
                files.extend(page.into_iter().filter(|file| !file.is_folder()));
                match next.filter(|token| !token.is_empty()) {
                    Some(token) => {
                        if token.len() > PAGE_TOKEN_MAX_LEN || !seen_tokens.insert(token.clone()) {
                            return Err(Error::internal());
                        }
                        page_token = Some(token);
                    }
                    None => break,
                }
            }
            for file in files.iter().filter(|file| file.is_trashed()) {
                self.untrash(file).await?;
            }
            let mut infos = Vec::new();
            for file in files {
                infos.push(self.resolve_object_info(file).await?);
            }
            sort_find_infos(&mut infos);
            provider_api::validate_find_result(&infos)
        })
    }

    fn list_page<'a>(
        &'a self,
        location_id: &'a ProviderObjectId,
        request: &'a PageRequest,
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, ListPage> {
        let location = location_id.as_str().to_owned();
        let page_size = request.page_size;
        let page_token = request.page_token.clone();
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(Error::cancelled());
            }
            let request = provider_api::validate_page_request(page_size, page_token.as_deref())?;
            self.verify_folder(&location).await?;
            if cancel.is_cancelled() {
                return Err(Error::cancelled());
            }
            let q = q_escape_parent(&location);
            let (files, next_token) = self
                .list_files(&q, request.page_token.as_deref(), request.page_size)
                .await?
                .into_parts();
            if cancel.is_cancelled() {
                return Err(Error::cancelled());
            }
            for file in files.iter().filter(|file| file.is_trashed()) {
                self.untrash(file).await?;
            }
            if cancel.is_cancelled() {
                return Err(Error::cancelled());
            }
            let mut items = Vec::new();
            for file in files.into_iter().filter(|file| !file.is_folder()) {
                items.push(self.resolve_object_info(file).await?);
            }
            provider_api::validate_list_page(&request, &items, next_token.as_deref())
        })
    }

    fn delete_object(&self, object_id: &ProviderObjectId) -> ProviderFuture<'_, ()> {
        let object = object_id.as_str().to_owned();
        Box::pin(async move {
            let encoded: String = url::form_urlencoded::byte_serialize(object.as_bytes()).collect();
            let url = self.config.api_url(&format!("/drive/v3/files/{encoded}"));
            let response =
                self.auth.execute(|token| self.http.delete(&url).bearer_auth(token)).await?;
            let status = response.status().as_u16();
            let retry_after = retry_after_from(&response);
            let body = read_text(response).await?;
            if (200..300).contains(&status) {
                return Ok(());
            }
            if status == 404 {
                return Err(Error::delete_not_found());
            }
            if status == 403 && crate::error_map::is_forbidden_reason(&body) {
                tracing::warn!(
                    object_id = %object,
                    "Drive refused a permanent delete; the object still occupies quota"
                );
                return Err(Error::delete_not_found());
            }
            Err(map_drive_error_with_retry(status, retry_after, &body, DriveOperation::Delete))
        })
    }

    fn revoke(&self) -> ProviderFuture<'_, ()> {
        Box::pin(async move { self.auth.revoke().await })
    }
}
