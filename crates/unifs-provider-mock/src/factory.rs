//! Factory construction and the `ProviderFactory` port (spec §4.1, §4.2).

use std::sync::{Arc, Mutex, MutexGuard};

use unifs_provider_api::{
    earliest_objects, validate_capabilities, validate_credentials, validate_display_identifier,
    validate_object_name, AuthHost, Clock, ConnectedAccount, Error, ObjectName,
    ProviderChecksumAlg, ProviderFactory, ProviderFuture, ProviderId, ProviderObjectId,
    ProviderTimestamp, QuotaState, StorageProvider,
};

use crate::clock::stamp_from_clock;
use crate::faults::Arm;
use crate::provider::MockProvider;
use crate::state::{
    credential_bytes, md5_checksum, parse_credential, Account, FactoryState, ROOT_NAME,
};
use crate::support::ready;

/// One in-memory factory. Two factories share no state (spec §1.2, §6.1).
#[derive(Clone)]
pub struct MockFactory {
    pub(crate) state: Arc<Mutex<FactoryState>>,
}

/// Builds a factory from injected services and configuration (spec §4.1, §5.1).
pub fn build_factory(
    clock: Arc<dyn Clock>,
    piece_alignment: u64,
    range_reads: bool,
    initial_quota: QuotaState,
) -> Result<MockFactory, Error> {
    let capabilities =
        validate_capabilities(piece_alignment, ProviderChecksumAlg::Md5, range_reads)?;
    Ok(MockFactory {
        state: Arc::new(Mutex::new(FactoryState {
            clock,
            alignment: capabilities.piece_alignment,
            range_reads: capabilities.range_reads,
            initial_quota,
            account_counter: 0,
            accounts: Vec::new(),
            authorize_arm: None,
        })),
    })
}

impl MockFactory {
    pub(crate) fn lock(&self) -> Result<MutexGuard<'_, FactoryState>, Error> {
        self.state.lock().map_err(|_| Error::internal())
    }

    /// Inserts one visible folder (spec §4.4, §6.4). `None` selects the managed root.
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

    /// Arms one one-shot fault for the next matching operation (spec §4.4, §7.3).
    pub fn arm_failure(
        &self,
        credentials: &[u8],
        operation: &str,
        code: &str,
        retry_after_ms: Option<u64>,
    ) -> Result<(), Error> {
        validate_credentials(credentials)?;
        // A disallowed pair leaves the queue unchanged (spec §4.4).
        let arm = Arm::build(operation, code, retry_after_ms)?;
        let mut state = self.lock()?;
        // Factory-level: the next authorize fails, and only an issued credential may arm it (§4.4, §6.2).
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

    /// Arms the upload fail-after limit; a later arm replaces an unspent one (spec §4.4).
    pub fn arm_fail_after_upload(&self, credentials: &[u8], limit: u64) -> Result<(), Error> {
        validate_credentials(credentials)?;
        let mut state = self.lock()?;
        let account = state
            .account_mut_by_credentials(credentials)
            .ok_or_else(Error::credentials_rejected)?;
        account.fail_after_upload = Some(limit);
        Ok(())
    }

    /// Arms the download fail-after limit for the next opened body (spec §4.4, §6.8).
    pub fn arm_fail_after_download(&self, credentials: &[u8], limit: u64) -> Result<(), Error> {
        validate_credentials(credentials)?;
        let mut state = self.lock()?;
        let account = state
            .account_mut_by_credentials(credentials)
            .ok_or_else(Error::credentials_rejected)?;
        account.fail_after_download = Some(limit);
        Ok(())
    }

    /// Replaces one visible object's bytes, size, MD5, and modified time (spec §4.4, §6.11).
    pub fn modify_object(
        &self,
        credentials: &[u8],
        object_id: &ProviderObjectId,
        bytes: &[u8],
    ) -> Result<(), Error> {
        validate_credentials(credentials)?;
        let mut state = self.lock()?;
        let known = state
            .account_mut_by_credentials(credentials)
            .ok_or_else(Error::credentials_rejected)?
            .object_info(object_id.as_str())
            .is_some();
        if !known {
            return Err(Error::stat_not_found());
        }
        // A clock failure leaves the object unchanged (spec §6.11).
        let stamp = stamp_from_clock(state.clock.as_ref())?;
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
        stored.bytes = bytes.to_vec();
        Ok(())
    }

    /// Removes one visible object outside the trait (spec §4.4, §6.5).
    pub fn delete_external(
        &self,
        credentials: &[u8],
        object_id: &ProviderObjectId,
    ) -> Result<(), Error> {
        validate_credentials(credentials)?;
        let mut state = self.lock()?;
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
        Ok(())
    }

    /// Replaces one visible object's creation time (spec §4.4, §6.11).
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

    /// Replaces one account's quota mode and total (spec §4.4, §6.5).
    pub fn set_quota(&self, credentials: &[u8], quota: QuotaState) -> Result<(), Error> {
        validate_credentials(credentials)?;
        let mut state = self.lock()?;
        let account = state
            .account_mut_by_credentials(credentials)
            .ok_or_else(Error::credentials_rejected)?;
        account.set_quota(quota);
        Ok(())
    }

    /// Removes one live session (spec §4.4, §6.6).
    pub fn drop_session(&self, credentials: &[u8], token: &[u8]) -> Result<(), Error> {
        validate_credentials(credentials)?;
        let mut state = self.lock()?;
        let account = state
            .account_mut_by_credentials(credentials)
            .ok_or_else(Error::credentials_rejected)?;
        let index = account
            .sessions
            .iter()
            .position(|session| session.token.as_slice() == token)
            .ok_or_else(Error::upload_session_missing)?;
        account.sessions.remove(index);
        Ok(())
    }
}

impl ProviderFactory for MockFactory {
    fn identify(&self) -> ProviderId {
        ProviderId::Gdrive
    }

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        ready(self.authorize_impl(host))
    }

    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, Error> {
        validate_credentials(credentials)?;
        let number = parse_credential(credentials).ok_or_else(Error::credentials_rejected)?;
        let state = self.lock()?;
        if state.accounts.iter().any(|account| account.matches_credentials(credentials)) {
            Ok(Box::new(MockProvider::new(self.clone(), number)))
        } else {
            Err(Error::credentials_rejected())
        }
    }
}

impl MockFactory {
    fn authorize_impl(&self, host: &dyn AuthHost) -> Result<ConnectedAccount, Error> {
        // One lock for the whole call, so other factory operations cannot interleave (spec §6.1).
        let mut state = self.lock()?;
        if host.cancel_flag().is_cancelled() {
            return Err(Error::cancelled());
        }
        // Section 6.2 step 2: an armed authorize failure returns that code.
        if let Some(arm) = state.authorize_arm.take() {
            return Err(arm.error);
        }
        host.clock().now().map_err(|_| Error::internal())?;

        let number = state.account_counter.saturating_add(1);
        let display_identifier = validate_display_identifier(&format!("user-{number}@mock.local"))?;
        let bytes = credential_bytes(number);
        let credentials = validate_credentials(&bytes)?;
        let quota = state.initial_quota;
        let alignment = state.alignment;
        let range_reads = state.range_reads;
        state.accounts.push(Account {
            number,
            display_identifier: display_identifier.clone(),
            credentials: bytes,
            alignment,
            range_reads,
            quota,
            pin_sum: 0,
            object_counter: 0,
            session_counter: 0,
            objects: Vec::new(),
            sessions: Vec::new(),
            fail_after_upload: None,
            fail_after_download: None,
            issued_page_tokens: Vec::new(),
            revoked: false,
            armed: None,
        });
        state.account_counter = number;
        Ok(ConnectedAccount {
            display_identifier,
            credentials,
            provider: Box::new(MockProvider::new(self.clone(), number)),
        })
    }
}
