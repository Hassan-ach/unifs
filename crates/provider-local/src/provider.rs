use provider_api::{
    download_plan, earliest_objects, validate_find_result, validate_list_page, validate_mime_type,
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

pub(crate) struct MockProvider {
    pub(crate) factory: MockFactory,
    pub(crate) account: u64,
}

impl MockProvider {
    pub(crate) fn new(factory: MockFactory, account: u64) -> Self {
        Self { factory, account }
    }
}

fn winner_id(children: Vec<ObjectInfo>) -> Result<ProviderObjectId, Error> {
    let winners = earliest_objects(&children);
    let winner = winners.first().ok_or_else(Error::object_id_invalid)?;
    ProviderObjectId::parse_bytes(&winner.provider_object_id)
        .map_err(|_| Error::object_id_invalid())
}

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

        if account.revoked {
            return Err(Error::auth_expired());
        }
        if let Some(arm) = account.armed.take_if(|arm| arm.operation == "capabilities") {
            return Err(arm.error);
        }
        Ok(Capabilities {
            piece_alignment: account.alignment,
            checksum_algorithm: ProviderChecksumAlg::Md5,
            range_reads: account.range_reads,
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
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            if account.revoked {
                return Err(Error::auth_expired());
            }
            if let Some(arm) = account.armed.take_if(|arm| arm.operation == "ensure_location") {
                return Err(arm.error);
            }

            let stamp = stamp_from_clock(state.clock.as_ref())?;
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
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
            let store = state.store.clone();
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            if account.revoked {
                return Err(Error::auth_expired());
            }

            validate_object_name(name.as_bytes())?;
            validate_mime_type(mime.as_bytes())?;
            if !account.is_folder(location_id.as_str()) {
                return Err(Error::location_not_found());
            }
            if let Some(error) = account.take_staged_arm("begin_upload") {
                return Err(error);
            }
            if let Some(arm) = account
                .armed
                .take_if(|arm| arm.operation == "begin_upload" && arm.staged_skip.is_none())
            {
                return Err(arm.error);
            }

            account.quota_allows(total_size)?;
            let token = account.next_session_token()?;
            let token_bytes = token.bytes().to_vec();
            if let Some(store) = store.as_ref() {
                store.write_staging(&token_bytes, &[])?;
            }
            account.sessions.push(StoredSession {
                token: token_bytes,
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
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            if account.revoked {
                return Err(Error::auth_expired());
            }
            if let Some(arm) = account.armed.take_if(|arm| arm.operation == "open_download") {
                return Err(arm.error);
            }
            let capabilities = Capabilities {
                piece_alignment: account.alignment,
                checksum_algorithm: ProviderChecksumAlg::Md5,
                range_reads: account.range_reads,
            };
            let stored = account
                .objects
                .iter()
                .find(|stored| {
                    stored.info.provider_object_id.as_slice() == object_id.as_str().as_bytes()
                })
                .ok_or_else(Error::download_not_found)?;
            let object_size = stored.info.size;

            let plan = download_plan(&capabilities, object_size, range)?;
            account.download_opens.push((object_id.as_str().to_owned(), range));

            let limit = account.fail_after_download.take();
            Ok(Box::new(MockDownloadBody {
                factory: self.factory.clone(),
                account: self.account,
                object_id: object_id.as_str().to_owned(),
                plan,
                object_size,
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

            let mut children = account.children(Some(location_id.as_str()), name.as_bytes());
            Account::sort_by_find_key(&mut children);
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
            if cancel.is_cancelled() {
                return Err(Error::cancelled());
            }
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            if account.revoked {
                return Err(Error::auth_expired());
            }

            let request = validate_page_request(request.page_size, request.page_token.as_deref())?;
            if !account.is_folder(location_id.as_str()) {
                return Err(Error::location_not_found());
            }
            if let Some(arm) = account.armed.take_if(|arm| arm.operation == "list_page") {
                return Err(arm.error);
            }

            let mut children = account.children_of(location_id.as_str());
            Account::sort_by_find_key(&mut children);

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
                return validate_list_page(&request, &[], None);
            }
            let end = skip.saturating_add(request.page_size).min(count);
            let skip_index = usize::try_from(skip).map_err(|_| Error::internal())?;
            let end_index = usize::try_from(end).map_err(|_| Error::internal())?;
            let items = children.get(skip_index..end_index).ok_or_else(Error::internal)?.to_vec();
            let next_token = if skip.saturating_add(request.page_size) < count {
                Some(skip.saturating_add(request.page_size).to_string())
            } else {
                None
            };
            let page = validate_list_page(&request, &items, next_token.as_deref())?;
            if let Some(token) = page.next_token.clone() {
                account.issued_page_tokens.push(token);
            }
            Ok(page)
        });
        ready(result)
    }

    fn delete_object(&self, object_id: &ProviderObjectId) -> ProviderFuture<'_, ()> {
        let result = self.factory.lock().and_then(|mut state| {
            let store = state.store.clone();
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            if account.revoked {
                return Err(Error::auth_expired());
            }
            if let Some(arm) = account.armed.take_if(|arm| arm.operation == "delete_object") {
                return Err(arm.error);
            }
            let known = account.objects.iter().any(|stored| {
                stored.info.provider_object_id.as_slice() == object_id.as_str().as_bytes()
            });
            if !known {
                return Err(Error::delete_not_found());
            }
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            let index = account
                .objects
                .iter()
                .position(|stored| {
                    stored.info.provider_object_id.as_slice() == object_id.as_str().as_bytes()
                })
                .ok_or_else(Error::delete_not_found)?;
            account.objects.remove(index);
            // Metadata is removed first: a crash before the blob is deleted
            // leaves an orphaned blob, which is harmless. The reverse order
            // would leave metadata pointing at a missing blob.
            if let Some(store) = store.as_ref() {
                store.remove(object_id)?;
            }
            Ok(())
        });
        ready(result)
    }

    fn revoke(&self) -> ProviderFuture<'_, ()> {
        let result = self.factory.lock().and_then(|mut state| {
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
