use provider_api::{
    earliest_objects, validate_credentials, validate_object_name, Error, ObjectName,
    ProviderObjectId, ProviderTimestamp, QuotaState,
};

use crate::clock::stamp_from_clock;
use crate::faults::Arm;
use crate::state::{md5_checksum, StateGuard, StoredKind, ROOT_NAME};

use super::MockFactory;

impl MockFactory {
    pub(crate) fn lock(&self) -> Result<StateGuard<'_>, Error> {
        self.state.lock().map(StateGuard::new).map_err(|_| Error::internal())
    }
    pub fn account_count(&self) -> usize {
        self.lock().map_or(0, |state| state.accounts.len())
    }

    pub fn persist_error(&self) -> Option<String> {
        self.lock().ok().and_then(|state| state.persist_failure.clone())
    }

    pub fn insert_folder(
        &self,
        credentials: &[u8],
        parent: Option<&ProviderObjectId>,
        name: &ObjectName,
        created_at: &str,
    ) -> Result<ProviderObjectId, Error> {
        validate_credentials(credentials)?;
        validate_object_name(name.as_bytes())?;
        if created_at.len() > ProviderTimestamp::MAX_ORIGINAL_LEN {
            return Err(Error::object_info_timestamp());
        }

        let mut state = self.lock()?;
        let account = state
            .account_mut_by_credentials(credentials)
            .ok_or_else(Error::credentials_rejected)?;
        let parent_id = match parent {
            None => {
                let children = account.children(None, ROOT_NAME);
                let winners = earliest_objects(&children);
                let root = winners.first().ok_or_else(Error::stat_not_found)?;
                let id = String::from_utf8(root.provider_object_id.clone())
                    .map_err(|_| Error::internal())?;
                if !account.is_folder(&id) {
                    return Err(Error::stat_not_found());
                }
                id
            }
            Some(id) => {
                if !account.is_folder(id.as_str()) {
                    return Err(Error::stat_not_found());
                }
                id.as_str().to_owned()
            }
        };
        let stamp = ProviderTimestamp::from_provider_string(created_at.to_owned());
        account.create_folder(Some(parent_id), name.as_bytes(), stamp)
    }

    pub fn arm_failure(
        &self,
        credentials: &[u8],
        operation: &str,
        code: &str,
        retry_after_ms: Option<u64>,
    ) -> Result<(), Error> {
        validate_credentials(credentials)?;

        let arm = Arm::build(operation, code, retry_after_ms)?;
        let mut state = self.lock()?;

        if operation == "authorize" {
            let known =
                state.accounts.iter().any(|account| account.matches_credentials(credentials));
            if !known {
                return Err(Error::credentials_rejected());
            }
            state.authorize_arm = Some(arm);
            return Ok(());
        }
        let account = state
            .account_mut_by_credentials(credentials)
            .ok_or_else(Error::credentials_rejected)?;
        account.armed = Some(arm);
        Ok(())
    }

    pub fn arm_failure_after(
        &self,
        credentials: &[u8],
        operation: &str,
        code: &str,
        retry_after_ms: Option<u64>,
        skip: u64,
    ) -> Result<(), Error> {
        validate_credentials(credentials)?;

        let arm = Arm::build_after(operation, code, retry_after_ms, skip)?;
        let mut state = self.lock()?;

        let account = state
            .account_mut_by_credentials(credentials)
            .ok_or_else(Error::credentials_rejected)?;
        account.armed = Some(arm);
        Ok(())
    }

    pub fn arm_fail_after_upload(&self, credentials: &[u8], limit: u64) -> Result<(), Error> {
        validate_credentials(credentials)?;
        let mut state = self.lock()?;
        let account = state
            .account_mut_by_credentials(credentials)
            .ok_or_else(Error::credentials_rejected)?;
        account.fail_after_upload = Some(limit);
        Ok(())
    }

    pub fn arm_fail_after_download(&self, credentials: &[u8], limit: u64) -> Result<(), Error> {
        validate_credentials(credentials)?;
        let mut state = self.lock()?;
        let account = state
            .account_mut_by_credentials(credentials)
            .ok_or_else(Error::credentials_rejected)?;
        account.fail_after_download = Some(limit);
        Ok(())
    }

    pub fn modify_object(
        &self,
        credentials: &[u8],
        object_id: &ProviderObjectId,
        bytes: &[u8],
    ) -> Result<(), Error> {
        validate_credentials(credentials)?;
        let mut state = self.lock()?;
        let store = state.store.clone();
        let known = state
            .account_mut_by_credentials(credentials)
            .ok_or_else(Error::credentials_rejected)?
            .objects
            .iter()
            .any(|stored| {
                stored.kind == StoredKind::File
                    && stored.info.provider_object_id.as_slice() == object_id.as_str().as_bytes()
            });
        if !known {
            return Err(Error::stat_not_found());
        }

        let stamp = stamp_from_clock(state.clock.as_ref())?;
        let has_store = state.store.is_some();
        if has_store {
            let store = store.as_ref().ok_or_else(Error::internal)?;
            store.write(object_id, bytes)?;
        }
        let account = state
            .account_mut_by_credentials(credentials)
            .ok_or_else(Error::credentials_rejected)?;
        let stored = account
            .objects
            .iter_mut()
            .find(|stored| {
                stored.info.provider_object_id.as_slice() == object_id.as_str().as_bytes()
            })
            .ok_or_else(Error::stat_not_found)?;
        stored.info.size = bytes.len() as u64;
        stored.info.checksum = Some(md5_checksum(bytes));
        stored.info.modified_at = stamp;
        if has_store {
            stored.bytes.clear();
        } else {
            stored.bytes = bytes.to_vec();
        }
        Ok(())
    }

    pub fn delete_external(
        &self,
        credentials: &[u8],
        object_id: &ProviderObjectId,
    ) -> Result<(), Error> {
        validate_credentials(credentials)?;
        let mut state = self.lock()?;
        let store = state.store.clone();
        let account = state
            .account_mut_by_credentials(credentials)
            .ok_or_else(Error::credentials_rejected)?;
        let index = account
            .objects
            .iter()
            .position(|stored| {
                stored.info.provider_object_id.as_slice() == object_id.as_str().as_bytes()
            })
            .ok_or_else(Error::stat_not_found)?;
        account.objects.remove(index);
        if let Some(store) = store.as_ref() {
            store.remove(object_id)?;
        }
        Ok(())
    }

    pub fn set_created_at(
        &self,
        credentials: &[u8],
        object_id: &ProviderObjectId,
        created_at: &str,
    ) -> Result<(), Error> {
        validate_credentials(credentials)?;
        if created_at.len() > ProviderTimestamp::MAX_ORIGINAL_LEN {
            return Err(Error::object_info_timestamp());
        }
        let mut state = self.lock()?;
        let account = state
            .account_mut_by_credentials(credentials)
            .ok_or_else(Error::credentials_rejected)?;
        let stored = account
            .objects
            .iter_mut()
            .find(|stored| {
                stored.info.provider_object_id.as_slice() == object_id.as_str().as_bytes()
            })
            .ok_or_else(Error::stat_not_found)?;
        stored.info.created_at = ProviderTimestamp::from_provider_string(created_at.to_owned());
        Ok(())
    }

    pub fn download_opens(
        &self,
        credentials: &[u8],
    ) -> Result<Vec<(String, Option<provider_api::ByteRange>)>, Error> {
        validate_credentials(credentials)?;
        let state = self.lock()?;
        let account = state
            .accounts
            .iter()
            .find(|account| account.matches_credentials(credentials))
            .ok_or_else(Error::credentials_rejected)?;
        Ok(account.download_opens.clone())
    }

    pub fn set_quota(&self, credentials: &[u8], quota: QuotaState) -> Result<(), Error> {
        validate_credentials(credentials)?;
        let mut state = self.lock()?;
        let account = state
            .account_mut_by_credentials(credentials)
            .ok_or_else(Error::credentials_rejected)?;
        account.set_quota(quota);
        Ok(())
    }

    pub fn drop_session(&self, credentials: &[u8], token: &[u8]) -> Result<(), Error> {
        validate_credentials(credentials)?;
        let mut state = self.lock()?;
        let store = state.store.clone();
        let account = state
            .account_mut_by_credentials(credentials)
            .ok_or_else(Error::credentials_rejected)?;
        let index = account
            .sessions
            .iter()
            .position(|session| session.token.as_slice() == token)
            .ok_or_else(Error::upload_session_missing)?;
        account.sessions.remove(index);
        if let Some(store) = store.as_ref() {
            store.remove_staging(token)?;
        }
        Ok(())
    }
}
