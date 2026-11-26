//! `StorageProvider` implementation for the in-memory mock (spec §4.3).
//!
//! Micro-features fill one operation at a time in the order of spec §11.

use unifs_provider_api::{
    download_plan, earliest_objects, validate_find_result, validate_mime_type,
    validate_object_info, validate_object_name, validate_page_request, AccountInfo, ByteRange,
    CancelFlag, Capabilities, DownloadBody, Error, ListPage, LocationKind, MimeType, ObjectInfo,
    ObjectName, PageRequest, ProviderChecksumAlg, ProviderFuture, ProviderObjectId,
    ProviderTimestamp, StorageProvider, UploadSession, UploadToken,
};

use crate::clock::stamp_from_clock;
use crate::download::MockDownloadBody;
use crate::factory::MockFactory;
use crate::session::MockUploadSession;
use crate::state::{location_name, Account, StoredSession, ROOT_NAME};
use crate::support::ready;

/// A provider bound to one authorized account (spec §6.1).
pub(crate) struct MockProvider {
    pub(crate) factory: MockFactory,
    pub(crate) account: u64,
}

impl MockProvider {
    pub(crate) fn new(factory: MockFactory, account: u64) -> Self {
        Self { factory, account }
    }
}

/// The first folder in the provider-api earliest subsequence (spec §6.4).
fn winner_id(children: Vec<ObjectInfo>) -> Result<ProviderObjectId, Error> {
    let winners = earliest_objects(&children);
    let winner = winners.first().ok_or_else(Error::object_id_invalid)?;
    ProviderObjectId::parse_bytes(&winner.provider_object_id)
        .map_err(|_| Error::object_id_invalid())
}

/// Lists, creates when empty, relists, and keeps the earliest folder (spec §6.4).
fn ensure_named(
    account: &mut Account,
    parent: Option<String>,
    name: &[u8],
    stamp: &ProviderTimestamp,
) -> Result<ProviderObjectId, Error> {
    let existing = account.children(parent.as_deref(), name);
    if !existing.is_empty() {
        return winner_id(existing);
    }
    account.create_folder(parent.clone(), name, stamp.clone())?;
    winner_id(account.children(parent.as_deref(), name))
}

impl StorageProvider for MockProvider {
    fn capabilities(&self) -> Result<Capabilities, Error> {
        let mut state = self.factory.lock()?;
        let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
        // Section 6.1 step 2: a revoked account refuses every operation but revoke.
        if account.revoked {
            return Err(Error::auth_expired());
        }
        if let Some(arm) = account.armed.take_if(|arm| arm.operation == "capabilities") {
            return Err(arm.error);
        }
        Ok(Capabilities {
            piece_alignment: state.alignment,
            checksum_algorithm: ProviderChecksumAlg::Md5,
            range_reads: state.range_reads,
        })
    }

    fn account_info(&self) -> ProviderFuture<'_, AccountInfo> {
        let result = self.factory.lock().and_then(|mut state| {
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            if account.revoked {
                return Err(Error::auth_expired());
            }
            if let Some(arm) = account.armed.take_if(|arm| arm.operation == "account_info") {
                return Err(arm.error);
            }
            Ok(AccountInfo {
                display_identifier: account.display_identifier.clone(),
                quota: account.reported_quota(),
            })
        });
        ready(result)
    }

    fn ensure_location(&self, kind: LocationKind) -> ProviderFuture<'_, ProviderObjectId> {
        let result = self.factory.lock().and_then(|mut state| {
            let stamp = stamp_from_clock(state.clock.as_ref())?;
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            if account.revoked {
                return Err(Error::auth_expired());
            }
            if let Some(arm) = account.armed.take_if(|arm| arm.operation == "ensure_location") {
                return Err(arm.error);
            }
            let root = ensure_named(account, None, ROOT_NAME, &stamp)?;
            ensure_named(account, Some(root.as_str().to_owned()), location_name(kind), &stamp)
        });
        ready(result)
    }

    fn begin_upload<'a>(
        &'a self,
        location_id: &'a ProviderObjectId,
        name: &'a ObjectName,
        total_size: u64,
        mime: &'a MimeType,
    ) -> ProviderFuture<'a, Box<dyn UploadSession>> {
        let result = self.factory.lock().and_then(|mut state| {
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            if account.revoked {
                return Err(Error::auth_expired());
            }
            // Section 6.6: name and MIME validation, then the location check.
            validate_object_name(name.as_bytes())?;
            validate_mime_type(mime.as_bytes())?;
            if !account.is_folder(location_id.as_str()) {
                return Err(Error::location_not_found());
            }
            if let Some(arm) = account.armed.take_if(|arm| arm.operation == "begin_upload") {
                return Err(arm.error);
            }
            // Finite-total rejection before the session exists (spec §6.5).
            account.quota_allows(total_size)?;
            let token = account.next_session_token()?;
            account.sessions.push(StoredSession {
                token: token.bytes().to_vec(),
                location: location_id.as_str().to_owned(),
                name: name.as_bytes().to_vec(),
                total_size,
                confirmed: 0,
                buffer: Vec::new(),
            });
            Ok(Box::new(MockUploadSession::new(self.factory.clone(), self.account, token))
                as Box<dyn UploadSession>)
        });
        ready(result)
    }

    fn resume_upload(&self, token: &UploadToken) -> ProviderFuture<'_, Box<dyn UploadSession>> {
        let result = self.factory.lock().and_then(|mut state| {
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            if account.revoked {
                return Err(Error::auth_expired());
            }
            if let Some(arm) = account.armed.take_if(|arm| arm.operation == "resume_upload") {
                return Err(arm.error);
            }
            if account.session(token.bytes()).is_none() {
                return Err(Error::upload_session_missing());
            }
            Ok(Box::new(MockUploadSession::new(self.factory.clone(), self.account, token.clone()))
                as Box<dyn UploadSession>)
        });
        ready(result)
    }

    fn open_download(
        &self,
        object_id: &ProviderObjectId,
        range: Option<ByteRange>,
    ) -> ProviderFuture<'_, Box<dyn DownloadBody>> {
        let result = self.factory.lock().and_then(|mut state| {
            let capabilities = Capabilities {
                piece_alignment: state.alignment,
                checksum_algorithm: ProviderChecksumAlg::Md5,
                range_reads: state.range_reads,
            };
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            if account.revoked {
                return Err(Error::auth_expired());
            }
            if let Some(arm) = account.armed.take_if(|arm| arm.operation == "open_download") {
                return Err(arm.error);
            }
            let stored = account
                .objects
                .iter()
                .find(|stored| {
                    stored.info.provider_object_id.as_slice() == object_id.as_str().as_bytes()
                })
                .ok_or_else(Error::download_not_found)?;
            // A rejected plan opens no body (spec §6.8).
            let plan = download_plan(&capabilities, stored.info.size, range)?;
            // Opening spends the assignment; the limit attaches to this body (§6.8).
            let limit = account.fail_after_download.take();
            Ok(Box::new(MockDownloadBody {
                factory: self.factory.clone(),
                account: self.account,
                object_id: object_id.as_str().to_owned(),
                plan,
                position: 0,
                limit,
                short: false,
            }) as Box<dyn DownloadBody>)
        });
        ready(result)
    }

    fn stat(&self, object_id: &ProviderObjectId) -> ProviderFuture<'_, ObjectInfo> {
        let result = self.factory.lock().and_then(|mut state| {
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            if account.revoked {
                return Err(Error::auth_expired());
            }
            if let Some(arm) = account.armed.take_if(|arm| arm.operation == "stat") {
                return Err(arm.error);
            }
            let info =
                account.object_info(object_id.as_str()).ok_or_else(Error::stat_not_found)?.clone();
            validate_object_info(&info)
        });
        ready(result)
    }

    fn find_by_name(
        &self,
        location_id: &ProviderObjectId,
        name: &ObjectName,
    ) -> ProviderFuture<'_, Vec<ObjectInfo>> {
        let result = self.factory.lock().and_then(|mut state| {
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            if account.revoked {
                return Err(Error::auth_expired());
            }
            if !account.is_folder(location_id.as_str()) {
                return Err(Error::location_not_found());
            }
            if let Some(arm) = account.armed.take_if(|arm| arm.operation == "find_by_name") {
                return Err(arm.error);
            }
            // Every visible child with that name, in the provider-api sort key
            // of creation time, name bytes, then id bytes (spec §4.3, §6.9).
            let mut children = account.children(Some(location_id.as_str()), name.as_bytes());
            children.sort_by(|left, right| {
                (&left.created_at, left.name.as_slice(), left.provider_object_id.as_slice()).cmp(&(
                    &right.created_at,
                    right.name.as_slice(),
                    right.provider_object_id.as_slice(),
                ))
            });
            validate_find_result(&children)
        });
        ready(result)
    }

    fn list_page<'a>(
        &'a self,
        location_id: &'a ProviderObjectId,
        request: &'a PageRequest,
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, ListPage> {
        let result = self.factory.lock().and_then(|mut state| {
            // Section 6.1 step 1: an already-set flag cancels before anything else.
            if cancel.is_cancelled() {
                return Err(Error::cancelled());
            }
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            if account.revoked {
                return Err(Error::auth_expired());
            }
            // Section 6.1 step 3: page-request checks run unchanged.
            let request = validate_page_request(request.page_size, request.page_token.as_deref())?;
            if !account.is_folder(location_id.as_str()) {
                return Err(Error::location_not_found());
            }
            if let Some(arm) = account.armed.take_if(|arm| arm.operation == "list_page") {
                return Err(arm.error);
            }

            // Children in the provider-api sort key (spec §6.9).
            let mut children = account.children_of(location_id.as_str());
            children.sort_by(|left, right| {
                (&left.created_at, left.name.as_slice(), left.provider_object_id.as_slice()).cmp(&(
                    &right.created_at,
                    right.name.as_slice(),
                    right.provider_object_id.as_slice(),
                ))
            });

            let skip = match request.page_token.as_deref() {
                None | Some("") => 0u64,
                Some(text) => {
                    let issued =
                        account.issued_page_tokens.iter().any(|candidate| candidate == text);
                    if !issued {
                        return Err(Error::internal());
                    }
                    text.parse::<u64>().map_err(|_| Error::internal())?
                }
            };

            let count = children.len() as u64;
            if skip >= count {
                return Ok(ListPage { items: Vec::new(), next_token: None });
            }
            let end = skip.saturating_add(request.page_size).min(count);
            let items =
                children.get(skip as usize..end as usize).ok_or_else(Error::internal)?.to_vec();
            let next_token = if skip.saturating_add(request.page_size) < count {
                let next_skip = skip.saturating_add(request.page_size);
                let text = next_skip.to_string();
                account.issued_page_tokens.push(text.clone());
                Some(text)
            } else {
                None
            };
            Ok(ListPage { items, next_token })
        });
        ready(result)
    }

    fn delete_object(&self, object_id: &ProviderObjectId) -> ProviderFuture<'_, ()> {
        let result = self.factory.lock().and_then(|mut state| {
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            if account.revoked {
                return Err(Error::auth_expired());
            }
            if let Some(arm) = account.armed.take_if(|arm| arm.operation == "delete_object") {
                return Err(arm.error);
            }
            let index = account
                .objects
                .iter()
                .position(|stored| {
                    stored.info.provider_object_id.as_slice() == object_id.as_str().as_bytes()
                })
                .ok_or_else(Error::delete_not_found)?;
            account.objects.remove(index);
            Ok(())
        });
        ready(result)
    }

    fn revoke(&self) -> ProviderFuture<'_, ()> {
        let result = self.factory.lock().and_then(|mut state| {
            // Sections 6.1 step 2 and 6.10: revoke never refuses a revoked account.
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            if let Some(arm) = account.armed.take_if(|arm| arm.operation == "revoke") {
                return Err(arm.error);
            }
            account.revoked = true;
            Ok(())
        });
        ready(result)
    }
}
