use std::sync::Arc;

use provider_api::{earliest_objects, Error, ObjectInfo, ProviderObjectId};
use reqwest::Client;

use crate::auth::Auth;
use crate::body::read_text;
use crate::config::GDriveConfig;
use crate::drive::{DriveFile, DriveList, FILE_FIELDS, FOLDER_MIME_TYPE, LIST_FIELDS};
use crate::error_map::{
    drive_reason, map_drive_error_with_retry, retry_after_from, DriveOperation,
};
use crate::q::q_escape_name_eq;
use crate::rate_limit::UploadRateLimiter;

use super::GDriveProvider;

impl GDriveProvider {
    pub(crate) fn new(
        auth: Arc<Auth>,
        config: GDriveConfig,
        http: Client,
        rate_limit: Arc<UploadRateLimiter>,
    ) -> Self {
        Self { auth, config, http, rate_limit }
    }

    pub(super) fn session_uri_allowed(&self, session_uri: &str) -> bool {
        let Ok(session) = url::Url::parse(session_uri) else {
            return false;
        };
        let Ok(api) = url::Url::parse(&self.config.api_base_url) else {
            return false;
        };
        session.scheme() == api.scheme()
            && session.host_str() == api.host_str()
            && session.port_or_known_default() == api.port_or_known_default()
            && session.username().is_empty()
            && session.password().is_none()
    }

    pub(super) async fn fetch_file(
        &self,
        object_id: &str,
        operation: DriveOperation,
    ) -> Result<DriveFile, Error> {
        let encoded: String = url::form_urlencoded::byte_serialize(object_id.as_bytes()).collect();
        let url = self.config.api_url(&format!("/drive/v3/files/{encoded}?fields={FILE_FIELDS}"));
        let response = self.auth.execute(|token| self.http.get(&url).bearer_auth(token)).await?;
        let body = checked_body(response, operation).await?;
        serde_json::from_str(&body).map_err(|_| Error::internal())
    }

    pub(super) async fn verify_folder(&self, location_id: &str) -> Result<(), Error> {
        let encoded: String =
            url::form_urlencoded::byte_serialize(location_id.as_bytes()).collect();
        let url = self
            .config
            .api_url(&format!("/drive/v3/files/{encoded}?fields=id,name,mimeType,trashed"));
        let response = self.auth.execute(|token| self.http.get(&url).bearer_auth(token)).await?;
        let status = response.status().as_u16();
        let retry_after = retry_after_from(&response);
        let body = read_text(response).await?;
        if !(200..300).contains(&status) {
            return Err(map_drive_error_with_retry(
                status,
                retry_after,
                &body,
                DriveOperation::Location,
            ));
        }
        let file: DriveFile = serde_json::from_str(&body).map_err(|_| Error::internal())?;
        if !file.is_folder() || file.is_trashed() {
            return Err(Error::location_not_found());
        }
        Ok(())
    }

    pub(super) async fn list_files(
        &self,
        q: &str,
        page_token: Option<&str>,
        page_size: u64,
    ) -> Result<DriveList, Error> {
        let mut url = self
            .config
            .api_url(&format!("/drive/v3/files?q={q}&pageSize={page_size}&fields={LIST_FIELDS}"));
        if let Some(token) = page_token {
            let encoded: String = url::form_urlencoded::byte_serialize(token.as_bytes()).collect();
            url.push_str("&pageToken=");
            url.push_str(&encoded);
        }
        let response = self.auth.execute(|token| self.http.get(&url).bearer_auth(token)).await?;
        let body = checked_body(response, DriveOperation::Location).await?;
        serde_json::from_str(&body).map_err(|_| Error::internal())
    }

    pub(super) async fn list_named(
        &self,
        parent: &str,
        name: &str,
    ) -> Result<Vec<DriveFile>, Error> {
        let q = q_escape_name_eq(name, parent);
        let (files, _) = self.list_files(&q, None, 1000).await?.into_parts();
        Ok(files.into_iter().filter(DriveFile::is_folder).collect())
    }

    pub(super) async fn create_folder(&self, parent: &str, name: &str) -> Result<DriveFile, Error> {
        let url = self.config.api_url(&format!("/drive/v3/files?fields={FILE_FIELDS}"));
        let body = serde_json::json!({
            "name": name,
            "mimeType": FOLDER_MIME_TYPE,
            "parents": [parent]
        });
        let response =
            self.auth.execute(|token| self.http.post(&url).bearer_auth(token).json(&body)).await?;
        let response_body = checked_body(response, DriveOperation::Location).await?;
        let file: DriveFile =
            serde_json::from_str(&response_body).map_err(|_| Error::internal())?;
        if !file.is_folder() {
            return Err(Error::location_not_found());
        }
        Ok(file)
    }

    pub(super) async fn untrash(&self, file: &DriveFile) -> Result<(), Error> {
        tracing::warn!(
            object_id = %file.id(),
            object_name = %file.name(),
            "untrashing a trashed Drive item"
        );
        let encoded_id: String =
            url::form_urlencoded::byte_serialize(file.id().as_bytes()).collect();
        let url =
            self.config.api_url(&format!("/drive/v3/files/{encoded_id}?fields={FILE_FIELDS}"));
        let body = serde_json::json!({ "trashed": false });
        let response =
            self.auth.execute(|token| self.http.patch(&url).bearer_auth(token).json(&body)).await?;
        if !(200..300).contains(&response.status().as_u16()) {
            return Err(Error::transient());
        }
        Ok(())
    }

    async fn ensure_drive_timestamps(
        &self,
        file: DriveFile,
        operation: DriveOperation,
    ) -> Result<DriveFile, Error> {
        if file.has_location_timestamps() {
            return Ok(file);
        }
        self.fetch_file(file.id(), operation).await
    }

    pub(super) async fn resolve_folder_for_election(
        &self,
        file: DriveFile,
    ) -> Result<ObjectInfo, Error> {
        let file = self.ensure_drive_timestamps(file, DriveOperation::Location).await?;
        file.folder_election_info()
    }

    pub(super) async fn resolve_object_info(&self, file: DriveFile) -> Result<ObjectInfo, Error> {
        let file = self.ensure_drive_timestamps(file, DriveOperation::Other).await?;
        file.object_info()
    }

    pub(super) async fn ensure_named(
        &self,
        parent: &str,
        name: &str,
    ) -> Result<ProviderObjectId, Error> {
        let outcome = self.ensure_named_inner(parent, name).await;
        if let Err(ref error) = outcome {
            tracing::warn!(parent, folder_name = name, code = error.code(), "ensure_named.failed");
        }
        outcome
    }

    async fn ensure_named_inner(
        &self,
        parent: &str,
        name: &str,
    ) -> Result<ProviderObjectId, Error> {
        let mut files = self.list_named(parent, name).await?;
        if files.is_empty() {
            let created = self.create_folder(parent, name).await?;
            files = self.list_named(parent, name).await?;
            if files.is_empty() {
                files.push(created);
            }
        }
        if files.is_empty() {
            tracing::warn!(
                parent,
                folder_name = name,
                "ensure_named found no folders after create"
            );
            return Err(Error::internal());
        }
        for file in files.iter().filter(|file| file.is_trashed()) {
            self.untrash(file).await?;
        }
        let mut infos = Vec::with_capacity(files.len());
        for file in &files {
            infos.push(self.resolve_folder_for_election(file.clone()).await?);
        }
        let winners = earliest_objects(&infos);
        let winner = winners.first().ok_or_else(Error::internal)?;
        ProviderObjectId::parse_bytes(&winner.provider_object_id)
            .map_err(|_| Error::object_id_invalid())
    }
}

pub(super) async fn checked_body(
    response: reqwest::Response,
    operation: DriveOperation,
) -> Result<String, Error> {
    let status = response.status().as_u16();
    let retry_after = retry_after_from(&response);
    let body = read_text(response).await?;
    if !(200..300).contains(&status) {
        let error = map_drive_error_with_retry(status, retry_after, &body, operation);
        let reason = drive_reason(&body);
        tracing::debug!(
            status,
            operation = ?operation,
            reason = %reason.as_deref().unwrap_or(""),
            error_code = %error.code(),
            retry_after_ms = retry_after,
            "drive.response_failed"
        );
        if error.code() == "provider.internal" {
            tracing::warn!(
                status,
                operation = ?operation,
                reason = reason.as_deref().unwrap_or(""),
                "drive.response_failed"
            );
        }
        return Err(error);
    }
    Ok(body)
}

pub(super) fn content_range_start(header: &str) -> Option<u64> {
    let rest = header.strip_prefix("bytes ")?;
    let (start, _) = rest.split_once('-')?;
    start.parse().ok()
}

pub(super) fn sort_find_infos(infos: &mut [ObjectInfo]) {
    infos.sort_by(|left, right| {
        left.created_at
            .cmp(&right.created_at)
            .then_with(|| left.name.cmp(&right.name))
            .then_with(|| left.provider_object_id.cmp(&right.provider_object_id))
    });
}
