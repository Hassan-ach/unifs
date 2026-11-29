use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use provider_api::{
    earliest_objects, validate_capabilities, validate_credentials, validate_display_identifier,
    validate_object_name, AuthHost, Clock, ConnectedAccount, Error, ObjectName,
    ProviderChecksumAlg, ProviderFactory, ProviderFuture, ProviderId, ProviderObjectId,
    ProviderTimestamp, QuotaState, StorageProvider,
};
use support::Rng;

use crate::clock::stamp_from_clock;
use crate::diagnostics::{PersistReporter, QuietReporter};
use crate::faults::Arm;
use crate::provider::MockProvider;
use crate::sleeper::{Sleeper, AUTHORIZE_CANCEL_POLL_MS};
use crate::state::{
    credential_bytes, md5_checksum, parse_credential, Account, FactoryState, StateGuard,
    StoredKind, ROOT_NAME,
};

pub const STATE_FILE_NAME: &str = "local-state";
const LEGACY_STATE_FILE_NAME: &str = "mock-state";

#[derive(Clone)]
pub struct MockFactory {
    pub(crate) state: Arc<Mutex<FactoryState>>,
    identity: ProviderId,
}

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
            authorize_delay_ms: 0,
            sleeper: None,
            persist: None,
            persist_failure: None,
            persist_reporter: Arc::new(QuietReporter),
            store: None,
        })),
        identity: ProviderId::Gdrive,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn build_dev_factory(
    clock: Arc<dyn Clock>,
    piece_alignment: u64,
    range_reads: bool,
    initial_quota: QuotaState,
    root: PathBuf,
    authorize_delay_ms: u64,
    sleeper: Arc<dyn Sleeper>,
    rng: Box<dyn Rng + Send>,
) -> Result<MockFactory, Error> {
    build_dev_factory_with_reporter(
        clock,
        piece_alignment,
        range_reads,
        initial_quota,
        root,
        authorize_delay_ms,
        sleeper,
        rng,
        Arc::new(QuietReporter),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn build_dev_factory_with_reporter(
    clock: Arc<dyn Clock>,
    piece_alignment: u64,
    range_reads: bool,
    initial_quota: QuotaState,
    root: PathBuf,
    authorize_delay_ms: u64,
    sleeper: Arc<dyn Sleeper>,
    rng: Box<dyn Rng + Send>,
    persist_reporter: Arc<dyn PersistReporter>,
) -> Result<MockFactory, Error> {
    let capabilities =
        validate_capabilities(piece_alignment, ProviderChecksumAlg::Md5, range_reads)?;
    std::fs::create_dir_all(&root).map_err(|_| Error::internal())?;
    let state_path = root.join(STATE_FILE_NAME);
    let legacy_state = root.join(LEGACY_STATE_FILE_NAME);
    if !state_path.exists() && legacy_state.exists() {
        std::fs::rename(&legacy_state, &state_path).map_err(|_| Error::internal())?;
    }
    let store = crate::object_store::ObjectStore::open(&root, rng)?;
    let (restored, read_failure) = match std::fs::read(&state_path) {
        Ok(bytes) => match crate::persist::decode_metadata(&bytes, &store) {
            Some(restored) => (Some(restored), None),
            None => (
                None,
                Some(
                    "local state was discarded because it is corrupt or in an unsupported format"
                        .to_owned(),
                ),
            ),
        },
        Err(error) if error.kind() == ErrorKind::NotFound => (None, None),
        Err(error) => {
            let message =
                format!("local state could not be read from {}: {error}", state_path.display());
            (None, Some(message))
        }
    };
    let mut state = FactoryState {
        clock,
        alignment: capabilities.piece_alignment,
        range_reads: capabilities.range_reads,
        initial_quota,
        account_counter: 0,
        accounts: Vec::new(),
        authorize_arm: None,
        authorize_delay_ms,
        sleeper: Some(sleeper),
        persist: Some(state_path),
        persist_failure: read_failure.clone(),
        persist_reporter,
        store: Some(Arc::new(store)),
    };
    if let Some(restored) = restored {
        if restored.missing_blobs > 0 {
            let message = format!(
                "{} local object blob(s) were missing and were skipped",
                restored.missing_blobs
            );
            state.persist_reporter.report(&message);
        }
        if restored.missing_sessions > 0 {
            let message = format!(
                "{} local upload session(s) were missing and were skipped",
                restored.missing_sessions
            );
            state.persist_reporter.report(&message);
        }
        state.account_counter = restored.account_counter;
        state.accounts = restored.accounts;
    }
    if let Some(message) = read_failure {
        state.persist_reporter.report(&message);
    }
    Ok(MockFactory { state: Arc::new(Mutex::new(state)), identity: ProviderId::Local })
}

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

impl ProviderFactory for MockFactory {
    fn identify(&self) -> ProviderId {
        self.identity
    }

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        Box::pin(self.authorize_impl(host))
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
    async fn authorize_impl(&self, host: &dyn AuthHost) -> Result<ConnectedAccount, Error> {
        self.await_authorize_delay(host).await?;
        let mut state = self.lock()?;
        if host.cancel_flag().is_cancelled() {
            return Err(Error::cancelled());
        }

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
            download_opens: Vec::new(),
        });
        state.account_counter = number;
        Ok(ConnectedAccount {
            display_identifier,
            credentials,
            provider: Box::new(MockProvider::new(self.clone(), number)),
        })
    }

    async fn await_authorize_delay(&self, host: &dyn AuthHost) -> Result<(), Error> {
        let start = host.clock().now().map_err(|_| Error::internal())?;
        let (delay_ms, sleeper) = {
            let state = self.lock()?;
            (state.authorize_delay_ms, state.sleeper.clone())
        };
        if delay_ms == 0 {
            return Ok(());
        }
        let sleeper = sleeper.ok_or_else(Error::internal)?;
        let delay = i64::try_from(delay_ms).map_err(|_| Error::internal())?;
        let deadline = start.unix_ms.saturating_add(delay);
        loop {
            if host.cancel_flag().is_cancelled() {
                return Err(Error::cancelled());
            }
            let now = host.clock().now().map_err(|_| Error::internal())?;
            if now.unix_ms >= deadline {
                return Ok(());
            }
            let remaining = (deadline - now.unix_ms).max(1);
            let chunk = u64::try_from(remaining)
                .map_err(|_| Error::internal())?
                .min(AUTHORIZE_CANCEL_POLL_MS);
            sleeper.sleep(chunk).await?;
        }
    }
}
