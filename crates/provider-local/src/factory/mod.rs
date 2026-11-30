use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use provider_api::{
    validate_capabilities, validate_credentials, validate_display_identifier, AuthHost, Clock,
    ConnectedAccount, Error, ProviderChecksumAlg, ProviderFactory, ProviderFuture, ProviderId,
    QuotaState, StorageProvider,
};
use support::Rng;

use crate::diagnostics::{PersistReporter, QuietReporter};
use crate::provider::MockProvider;
use crate::sleeper::{Sleeper, AUTHORIZE_CANCEL_POLL_MS};
use crate::state::{credential_bytes, parse_credential, Account, FactoryState};

pub const STATE_FILE_NAME: &str = "local-state";
const LEGACY_STATE_FILE_NAME: &str = "mock-state";

#[derive(Clone)]
pub struct MockFactory {
    pub(crate) state: Arc<Mutex<FactoryState>>,
    identity: ProviderId,
}

mod controls;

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
