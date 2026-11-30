struct FailingEnsureLocationProvider {
    inner: Box<dyn StorageProvider>,
    fail: Arc<AtomicBool>,
}

impl StorageProvider for FailingEnsureLocationProvider {
    fn capabilities(&self) -> Result<Capabilities, ProviderError> {
        self.inner.capabilities()
    }

    fn account_info(&self) -> ProviderFuture<'_, provider_api::AccountInfo> {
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

    fn account_info(&self) -> ProviderFuture<'_, provider_api::AccountInfo> {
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

