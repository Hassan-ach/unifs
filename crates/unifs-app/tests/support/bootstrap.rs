use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use unifs_app::UnifsAppBuilder;
use unifs_credstore::{
    CredStore, CredentialSlot, Error as CredStoreError, MemoryCredStore, SecretBytes,
};
use unifs_protocol::{
    Command, CommandEnvelope, CommandHandle, CommandResult, CoreHandle, Query, QueryHandle,
    QueryReply, QueryResult, RequestEvent, SecretString,
};
use unifs_provider_api::{
    validate_display_identifier, AuthHost, ByteRange, CancelFlag, Capabilities, ConnectedAccount,
    CredentialUpdate, Credentials, DisplayIdentifier, DownloadBody, Error as ProviderError,
    ListPage, LocationKind, MimeType, ObjectInfo, ObjectName, PageRequest, ProviderFactory,
    ProviderFuture, ProviderObjectId, QuotaState, StorageProvider, UploadSession, UploadToken,
};
use unifs_provider_mock::MockFactory;
use unifs_support::Clock;
use unifs_testkit::{build_fixed_rng, build_manual_clock};
use unifs_types::{AccountId, EncryptionMode, ProviderId, RequestId, VaultId};
use uuid::Uuid;

struct CapturingFactory {
    inner: Arc<MockFactory>,
    updates: Mutex<Vec<Arc<dyn CredentialUpdate>>>,
    fail_restore: AtomicBool,
}

impl CapturingFactory {
    fn take_updates(&self) -> Vec<Arc<dyn CredentialUpdate>> {
        std::mem::take(&mut self.updates.lock().unwrap())
    }

    fn fail_next_restore(&self) {
        self.fail_restore.store(true, Ordering::SeqCst);
    }
}

impl ProviderFactory for CapturingFactory {
    fn identify(&self) -> ProviderId {
        self.inner.identify()
    }

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        self.inner.authorize(host)
    }

    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, ProviderError> {
        self.inner.restore(credentials)
    }

    fn restore_with_credential_update(
        &self,
        credentials: &[u8],
        update: Option<Arc<dyn CredentialUpdate>>,
    ) -> Result<Box<dyn StorageProvider>, ProviderError> {
        if let Some(update) = update {
            self.updates.lock().unwrap().push(update);
        }
        if self.fail_restore.swap(false, Ordering::SeqCst) {
            return Err(ProviderError::transient());
        }
        self.inner.restore_with_credential_update(credentials, None)
    }
}

struct StableIdentityFactory {
    inner: Arc<MockFactory>,
    identity: Mutex<Option<(DisplayIdentifier, Credentials)>>,
}

impl ProviderFactory for StableIdentityFactory {
    fn identify(&self) -> ProviderId {
        self.inner.identify()
    }

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        Box::pin(async move {
            let initial = self.inner.authorize(host).await?;
            let mut identity = self.identity.lock().unwrap();
            if let Some((display, credentials)) = identity.as_ref() {
                let provider =
                    self.inner.restore_with_credential_update(credentials.bytes(), None)?;
                return Ok(ConnectedAccount {
                    display_identifier: display.clone(),
                    credentials: credentials.clone(),
                    provider,
                });
            }
            *identity = Some((initial.display_identifier.clone(), initial.credentials.clone()));
            Ok(initial)
        })
    }

    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, ProviderError> {
        self.inner.restore(credentials)
    }

    fn restore_with_credential_update(
        &self,
        credentials: &[u8],
        update: Option<Arc<dyn CredentialUpdate>>,
    ) -> Result<Box<dyn StorageProvider>, ProviderError> {
        self.inner.restore_with_credential_update(credentials, update)
    }
}

struct DisplayChangingFactory {
    inner: Arc<dyn ProviderFactory>,
    display: DisplayIdentifier,
}

impl ProviderFactory for DisplayChangingFactory {
    fn identify(&self) -> ProviderId {
        self.inner.identify()
    }

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        Box::pin(async move {
            let mut account = self.inner.authorize(host).await?;
            account.display_identifier = self.display.clone();
            Ok(account)
        })
    }

    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, ProviderError> {
        self.inner.restore(credentials)
    }

    fn restore_with_credential_update(
        &self,
        credentials: &[u8],
        update: Option<Arc<dyn CredentialUpdate>>,
    ) -> Result<Box<dyn StorageProvider>, ProviderError> {
        self.inner.restore_with_credential_update(credentials, update)
    }
}

struct FailingRestoreFactory {
    inner: Arc<MockFactory>,
    fail_restore: AtomicBool,
}

impl FailingRestoreFactory {
    fn fail_next_restore(&self) {
        self.fail_restore.store(true, Ordering::SeqCst);
    }
}

impl ProviderFactory for FailingRestoreFactory {
    fn identify(&self) -> ProviderId {
        self.inner.identify()
    }

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        self.inner.authorize(host)
    }

    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, ProviderError> {
        self.inner.restore(credentials)
    }

    fn restore_with_credential_update(
        &self,
        credentials: &[u8],
        update: Option<Arc<dyn CredentialUpdate>>,
    ) -> Result<Box<dyn StorageProvider>, ProviderError> {
        if self.fail_restore.swap(false, Ordering::SeqCst) {
            return Err(ProviderError::transient());
        }
        self.inner.restore_with_credential_update(credentials, update)
    }
}

struct FailFirstRestoresFactory {
    inner: Arc<MockFactory>,
    remaining: AtomicUsize,
}

impl FailFirstRestoresFactory {
    fn new(inner: Arc<MockFactory>, count: usize) -> Self {
        Self { inner, remaining: AtomicUsize::new(count) }
    }
}

impl ProviderFactory for FailFirstRestoresFactory {
    fn identify(&self) -> ProviderId {
        self.inner.identify()
    }

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        self.inner.authorize(host)
    }

    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, ProviderError> {
        self.inner.restore(credentials)
    }

    fn restore_with_credential_update(
        &self,
        credentials: &[u8],
        update: Option<Arc<dyn CredentialUpdate>>,
    ) -> Result<Box<dyn StorageProvider>, ProviderError> {
        if self.remaining.load(Ordering::SeqCst) > 0 {
            self.remaining.fetch_sub(1, Ordering::SeqCst);
            return Err(ProviderError::transient());
        }
        self.inner.restore_with_credential_update(credentials, update)
    }
}

struct FailingLoadCredStore {
    inner: Arc<MemoryCredStore>,
    fail_load: AtomicBool,
}

impl FailingLoadCredStore {
    fn fail_next_load(&self) {
        self.fail_load.store(true, Ordering::SeqCst);
    }
}

impl CredStore for FailingLoadCredStore {
    fn probe(&self) -> Result<(), CredStoreError> {
        self.inner.probe()
    }

    fn store(&self, slot: &CredentialSlot, secret: &SecretBytes) -> Result<(), CredStoreError> {
        self.inner.store(slot, secret)
    }

    fn load(&self, slot: &CredentialSlot) -> Result<Option<SecretBytes>, CredStoreError> {
        if self.fail_load.swap(false, Ordering::SeqCst) {
            return Err(CredStoreError::unavailable());
        }
        self.inner.load(slot)
    }

    fn delete(&self, slot: &CredentialSlot) -> Result<(), CredStoreError> {
        self.inner.delete(slot)
    }
}

struct FailingSecondaryTargetCredStore {
    inner: Arc<MemoryCredStore>,
    target: Mutex<Option<(AccountId, VaultId)>>,
    fail: AtomicBool,
    stores: Mutex<Vec<CredentialSlot>>,
}

impl FailingSecondaryTargetCredStore {
    fn arm(&self, account_id: AccountId, bootstrap: VaultId) {
        *self.target.lock().unwrap() = Some((account_id, bootstrap));
        self.fail.store(true, Ordering::SeqCst);
    }

    fn disarm(&self) {
        self.fail.store(false, Ordering::SeqCst);
    }

    fn stored_slots(&self) -> Vec<CredentialSlot> {
        self.stores.lock().unwrap().clone()
    }
}

impl CredStore for FailingSecondaryTargetCredStore {
    fn probe(&self) -> Result<(), CredStoreError> {
        self.inner.probe()
    }

    fn store(&self, slot: &CredentialSlot, secret: &SecretBytes) -> Result<(), CredStoreError> {
        self.stores.lock().unwrap().push(*slot);
        self.inner.store(slot, secret)
    }

    fn load(&self, slot: &CredentialSlot) -> Result<Option<SecretBytes>, CredStoreError> {
        let target = *self.target.lock().unwrap();
        let is_target = target.is_some_and(|(account_id, bootstrap)| {
            slot.account_id() == Some(account_id) && slot.vault_id() != bootstrap
        });
        if self.fail.load(Ordering::SeqCst) && is_target {
            return Err(CredStoreError::unavailable());
        }
        self.inner.load(slot)
    }

    fn delete(&self, slot: &CredentialSlot) -> Result<(), CredStoreError> {
        self.inner.delete(slot)
    }
}

struct FailSecondRestoreFactory {
    inner: Arc<MockFactory>,
    armed: AtomicBool,
    count: AtomicUsize,
}

impl FailSecondRestoreFactory {
    fn arm(&self) {
        self.count.store(0, Ordering::SeqCst);
        self.armed.store(true, Ordering::SeqCst);
    }
}

impl ProviderFactory for FailSecondRestoreFactory {
    fn identify(&self) -> ProviderId {
        self.inner.identify()
    }

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        self.inner.authorize(host)
    }

    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, ProviderError> {
        self.inner.restore(credentials)
    }

    fn restore_with_credential_update(
        &self,
        credentials: &[u8],
        update: Option<Arc<dyn CredentialUpdate>>,
    ) -> Result<Box<dyn StorageProvider>, ProviderError> {
        let index = self.count.fetch_add(1, Ordering::SeqCst);
        if index == 1 && self.armed.swap(false, Ordering::SeqCst) {
            return Err(ProviderError::transient());
        }
        self.inner.restore_with_credential_update(credentials, update)
    }
}

struct FailingAccountRestoreFactory {
    inner: Arc<MockFactory>,
    credentials: Vec<u8>,
    armed: AtomicBool,
}

impl ProviderFactory for FailingAccountRestoreFactory {
    fn identify(&self) -> ProviderId {
        self.inner.identify()
    }

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        self.inner.authorize(host)
    }

    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, ProviderError> {
        self.inner.restore(credentials)
    }

    fn restore_with_credential_update(
        &self,
        credentials: &[u8],
        update: Option<Arc<dyn CredentialUpdate>>,
    ) -> Result<Box<dyn StorageProvider>, ProviderError> {
        if self.armed.load(Ordering::SeqCst) && credentials == self.credentials {
            return Err(ProviderError::transient());
        }
        self.inner.restore_with_credential_update(credentials, update)
    }
}

struct FailingStoreCredStore {
    inner: Arc<MemoryCredStore>,
    fail_store: AtomicBool,
}

impl FailingStoreCredStore {
    fn arm(&self) {
        self.fail_store.store(true, Ordering::SeqCst);
    }
}

impl CredStore for FailingStoreCredStore {
    fn probe(&self) -> Result<(), CredStoreError> {
        self.inner.probe()
    }

    fn store(&self, slot: &CredentialSlot, secret: &SecretBytes) -> Result<(), CredStoreError> {
        if self.fail_store.swap(false, Ordering::SeqCst) {
            return Err(CredStoreError::unavailable());
        }
        self.inner.store(slot, secret)
    }

    fn load(&self, slot: &CredentialSlot) -> Result<Option<SecretBytes>, CredStoreError> {
        self.inner.load(slot)
    }

    fn delete(&self, slot: &CredentialSlot) -> Result<(), CredStoreError> {
        self.inner.delete(slot)
    }
}

struct FailNthStoreCredStore {
    inner: Arc<MemoryCredStore>,
    fail_at: AtomicUsize,
    stores: AtomicUsize,
}

impl FailNthStoreCredStore {
    fn new(inner: Arc<MemoryCredStore>) -> Self {
        Self { inner, fail_at: AtomicUsize::new(usize::MAX), stores: AtomicUsize::new(0) }
    }

    fn arm(&self, fail_at: usize) {
        self.stores.store(0, Ordering::SeqCst);
        self.fail_at.store(fail_at, Ordering::SeqCst);
    }

    fn disarm(&self) {
        self.fail_at.store(usize::MAX, Ordering::SeqCst);
    }
}

impl CredStore for FailNthStoreCredStore {
    fn probe(&self) -> Result<(), CredStoreError> {
        self.inner.probe()
    }

    fn store(&self, slot: &CredentialSlot, secret: &SecretBytes) -> Result<(), CredStoreError> {
        let index = self.stores.fetch_add(1, Ordering::SeqCst);
        if index == self.fail_at.load(Ordering::SeqCst) {
            return Err(CredStoreError::unavailable());
        }
        self.inner.store(slot, secret)
    }

    fn load(&self, slot: &CredentialSlot) -> Result<Option<SecretBytes>, CredStoreError> {
        self.inner.load(slot)
    }

    fn delete(&self, slot: &CredentialSlot) -> Result<(), CredStoreError> {
        self.inner.delete(slot)
    }
}

struct FailingDeleteCredStore {
    inner: Arc<MemoryCredStore>,
    fail_delete: AtomicBool,
    fail_next_delete: AtomicBool,
    deletes: Mutex<Vec<CredentialSlot>>,
}

impl FailingDeleteCredStore {
    fn arm(&self) {
        self.fail_delete.store(true, Ordering::SeqCst);
    }

    fn disarm(&self) {
        self.fail_delete.store(false, Ordering::SeqCst);
    }

    fn fail_next_delete(&self) {
        self.fail_next_delete.store(true, Ordering::SeqCst);
    }

    fn deleted_slots(&self) -> Vec<CredentialSlot> {
        self.deletes.lock().unwrap().clone()
    }
}

impl CredStore for FailingDeleteCredStore {
    fn probe(&self) -> Result<(), CredStoreError> {
        self.inner.probe()
    }

    fn store(&self, slot: &CredentialSlot, secret: &SecretBytes) -> Result<(), CredStoreError> {
        self.inner.store(slot, secret)
    }

    fn load(&self, slot: &CredentialSlot) -> Result<Option<SecretBytes>, CredStoreError> {
        self.inner.load(slot)
    }

    fn delete(&self, slot: &CredentialSlot) -> Result<(), CredStoreError> {
        self.deletes.lock().unwrap().push(*slot);
        if self.fail_delete.load(Ordering::SeqCst)
            || self.fail_next_delete.swap(false, Ordering::SeqCst)
        {
            return Err(CredStoreError::unavailable());
        }
        self.inner.delete(slot)
    }
}

struct FailingEnsureLocationProvider {
    inner: Box<dyn StorageProvider>,
    fail: Arc<AtomicBool>,
}

impl StorageProvider for FailingEnsureLocationProvider {
    fn capabilities(&self) -> Result<Capabilities, ProviderError> {
        self.inner.capabilities()
    }

    fn account_info(&self) -> ProviderFuture<'_, unifs_provider_api::AccountInfo> {
        self.inner.account_info()
    }

    fn ensure_location(&self, kind: LocationKind) -> ProviderFuture<'_, ProviderObjectId> {
        Box::pin(async move {
            if self.fail.swap(false, Ordering::SeqCst) {
                return Err(ProviderError::transient());
            }
            self.inner.ensure_location(kind).await
        })
    }

    fn begin_upload<'a>(
        &'a self,
        location_id: &'a ProviderObjectId,
        name: &'a ObjectName,
        total_size: u64,
        mime: &'a MimeType,
    ) -> ProviderFuture<'a, Box<dyn UploadSession>> {
        self.inner.begin_upload(location_id, name, total_size, mime)
    }

    fn resume_upload(&self, token: &UploadToken) -> ProviderFuture<'_, Box<dyn UploadSession>> {
        self.inner.resume_upload(token)
    }

    fn open_download(
        &self,
        object_id: &ProviderObjectId,
        range: Option<ByteRange>,
    ) -> ProviderFuture<'_, Box<dyn DownloadBody>> {
        self.inner.open_download(object_id, range)
    }

    fn stat(&self, object_id: &ProviderObjectId) -> ProviderFuture<'_, ObjectInfo> {
        self.inner.stat(object_id)
    }

    fn find_by_name(
        &self,
        location_id: &ProviderObjectId,
        name: &ObjectName,
    ) -> ProviderFuture<'_, Vec<ObjectInfo>> {
        self.inner.find_by_name(location_id, name)
    }

    fn list_page<'a>(
        &'a self,
        location_id: &'a ProviderObjectId,
        request: &'a PageRequest,
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, ListPage> {
        self.inner.list_page(location_id, request, cancel)
    }

    fn delete_object(&self, object_id: &ProviderObjectId) -> ProviderFuture<'_, ()> {
        self.inner.delete_object(object_id)
    }

    fn revoke(&self) -> ProviderFuture<'_, ()> {
        self.inner.revoke()
    }
}

struct FailEnsureLocationFactory {
    inner: Arc<MockFactory>,
    fail: Arc<AtomicBool>,
}

impl FailEnsureLocationFactory {
    fn new(inner: Arc<MockFactory>) -> Self {
        Self { inner, fail: Arc::new(AtomicBool::new(false)) }
    }

    fn arm(&self) {
        self.fail.store(true, Ordering::SeqCst);
    }
}

impl ProviderFactory for FailEnsureLocationFactory {
    fn identify(&self) -> ProviderId {
        self.inner.identify()
    }

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        self.inner.authorize(host)
    }

    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, ProviderError> {
        self.inner.restore(credentials)
    }

    fn restore_with_credential_update(
        &self,
        credentials: &[u8],
        update: Option<Arc<dyn CredentialUpdate>>,
    ) -> Result<Box<dyn StorageProvider>, ProviderError> {
        let provider = self.inner.restore_with_credential_update(credentials, update)?;
        Ok(Box::new(FailingEnsureLocationProvider {
            inner: provider,
            fail: Arc::clone(&self.fail),
        }))
    }
}

struct RotatingOnRestoreFactory {
    inner: Arc<MockFactory>,
    rotate: AtomicBool,
}

impl RotatingOnRestoreFactory {
    fn arm(&self) {
        self.rotate.store(true, Ordering::SeqCst);
    }
}

impl ProviderFactory for RotatingOnRestoreFactory {
    fn identify(&self) -> ProviderId {
        self.inner.identify()
    }

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        self.inner.authorize(host)
    }

    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, ProviderError> {
        self.inner.restore(credentials)
    }

    fn restore_with_credential_update(
        &self,
        credentials: &[u8],
        update: Option<Arc<dyn CredentialUpdate>>,
    ) -> Result<Box<dyn StorageProvider>, ProviderError> {
        let provider = self.inner.restore_with_credential_update(credentials, update.clone())?;
        if self.rotate.swap(false, Ordering::SeqCst) {
            if let Some(update) = update {
                update.update(b"rotated during restore")?;
            }
        }
        Ok(provider)
    }
}

struct RotatingOnLocationProvider {
    inner: Box<dyn StorageProvider>,
    update: Option<Arc<dyn CredentialUpdate>>,
}

impl StorageProvider for RotatingOnLocationProvider {
    fn capabilities(&self) -> Result<Capabilities, ProviderError> {
        self.inner.capabilities()
    }

    fn account_info(&self) -> ProviderFuture<'_, unifs_provider_api::AccountInfo> {
        self.inner.account_info()
    }

    fn ensure_location(&self, kind: LocationKind) -> ProviderFuture<'_, ProviderObjectId> {
        Box::pin(async move {
            if let Some(update) = &self.update {
                update.update(b"rotated during upload")?;
            }
            self.inner.ensure_location(kind).await
        })
    }

    fn begin_upload<'a>(
        &'a self,
        location_id: &'a ProviderObjectId,
        name: &'a ObjectName,
        total_size: u64,
        mime: &'a MimeType,
    ) -> ProviderFuture<'a, Box<dyn UploadSession>> {
        self.inner.begin_upload(location_id, name, total_size, mime)
    }

    fn resume_upload(&self, token: &UploadToken) -> ProviderFuture<'_, Box<dyn UploadSession>> {
        self.inner.resume_upload(token)
    }

    fn open_download(
        &self,
        object_id: &ProviderObjectId,
        range: Option<ByteRange>,
    ) -> ProviderFuture<'_, Box<dyn DownloadBody>> {
        self.inner.open_download(object_id, range)
    }

    fn stat(&self, object_id: &ProviderObjectId) -> ProviderFuture<'_, ObjectInfo> {
        self.inner.stat(object_id)
    }

    fn find_by_name(
        &self,
        location_id: &ProviderObjectId,
        name: &ObjectName,
    ) -> ProviderFuture<'_, Vec<ObjectInfo>> {
        self.inner.find_by_name(location_id, name)
    }

    fn list_page<'a>(
        &'a self,
        location_id: &'a ProviderObjectId,
        request: &'a PageRequest,
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, ListPage> {
        self.inner.list_page(location_id, request, cancel)
    }

    fn delete_object(&self, object_id: &ProviderObjectId) -> ProviderFuture<'_, ()> {
        self.inner.delete_object(object_id)
    }

    fn revoke(&self) -> ProviderFuture<'_, ()> {
        self.inner.revoke()
    }
}

struct RotatingFactory {
    inner: Arc<MockFactory>,
    update: Mutex<Option<Arc<dyn CredentialUpdate>>>,
}

impl ProviderFactory for RotatingFactory {
    fn identify(&self) -> ProviderId {
        self.inner.identify()
    }

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        self.inner.authorize(host)
    }

    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, ProviderError> {
        self.inner.restore(credentials)
    }

    fn restore_with_credential_update(
        &self,
        credentials: &[u8],
        update: Option<Arc<dyn CredentialUpdate>>,
    ) -> Result<Box<dyn StorageProvider>, ProviderError> {
        let provider = self.inner.restore_with_credential_update(credentials, None)?;
        *self.update.lock().unwrap() = update.clone();
        Ok(Box::new(RotatingOnLocationProvider { inner: provider, update }))
    }
}

fn build_app(
    path: PathBuf,
    factory: impl Into<Option<Arc<dyn ProviderFactory>>>,
    credstore: impl Into<Arc<dyn CredStore>>,
) -> (unifs_app::UnifsApp, CoreHandle) {
    let factory = factory.into();
    let credstore = credstore.into();
    let clock = Arc::new(build_manual_clock(crate::common::START_MS).expect("clock"));
    let files = Arc::new(crate::common::MemoryFiles::new());
    let browser = Arc::new(crate::common::RecordingBrowser::new());
    let mut builder = UnifsAppBuilder::new()
        .with_config(crate::common::test_config())
        .with_database_path(Some(path))
        .with_clock(Arc::clone(&clock) as Arc<dyn Clock>)
        .with_rng(Box::new(build_fixed_rng(42)))
        .with_credstore(credstore)
        .with_files(files)
        .with_browser(browser)
        .with_bus_capacity(128, 128, 512);
    if let Some(factory) = factory {
        builder = builder.with_provider_factory(factory);
    }
    let app = builder.build().expect("app");
    let handle = app.handle();
    (app, handle)
}

async fn submit(handle: &CoreHandle, command: Command) -> Vec<RequestEvent> {
    let request_id = RequestId::from_uuid(Uuid::new_v4());
    let handle: CommandHandle =
        handle.submit(CommandEnvelope::new(request_id, command)).expect("submit");
    let mut events = Vec::new();
    loop {
        let event = handle.event_receiver().recv().await.expect("event");
        let terminal = event.is_terminal();
        events.push(event);
        if terminal {
            return events;
        }
    }
}

async fn query(handle: &CoreHandle, query: Query) -> QueryReply {
    let handle: QueryHandle = handle.query(query).expect("query");
    handle.reply_receiver().recv().await.expect("query reply")
}

fn connect_command() -> Command {
    Command::ConnectAccount { provider: ProviderId::Gdrive, reconnect_account_id: None }
}

fn reconnect_command(account_id: unifs_types::AccountId) -> Command {
    Command::ConnectAccount { provider: ProviderId::Gdrive, reconnect_account_id: Some(account_id) }
}

fn create_command() -> Command {
    Command::CreateVault {
        password: SecretString::new(crate::common::PASSWORD),
        encryption_default: EncryptionMode::Plain,
    }
}
