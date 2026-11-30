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

