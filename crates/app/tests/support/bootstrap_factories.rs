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

