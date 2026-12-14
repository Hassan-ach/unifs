use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use provider_api::{
    AccountInfo, ByteRange, CancelFlag, Capabilities, DownloadBody, Error as ProviderError,
    ListPage, LocationKind, MimeType, ObjectInfo, ObjectName, PageRequest, ProviderChecksumAlg,
    ProviderFuture, ProviderObjectId, StorageProvider, UploadSession, UploadToken,
};
use types::{AccountId, AccountRecord, AccountRole, AccountStatus, ProviderId};
use uuid::Uuid;

use super::{rollback_reconnect_runtime, RuntimeSnapshot};
use crate::state::{AccountRuntime, LocationIds};

use super::same_display_identifier;

struct NoopProvider;

impl NoopProvider {
    fn unreachable<T>() -> ProviderFuture<'static, T> {
        Box::pin(async { Err(ProviderError::internal()) })
    }
}

impl StorageProvider for NoopProvider {
    fn capabilities(&self) -> Result<Capabilities, ProviderError> {
        Ok(Capabilities {
            piece_alignment: 1,
            checksum_algorithm: ProviderChecksumAlg::Md5,
            range_reads: false,
        })
    }

    fn account_info(&self) -> ProviderFuture<'_, AccountInfo> {
        Self::unreachable()
    }

    fn ensure_location(&self, _kind: LocationKind) -> ProviderFuture<'_, ProviderObjectId> {
        Self::unreachable()
    }

    fn begin_upload<'a>(
        &'a self,
        _location_id: &'a ProviderObjectId,
        _name: &'a ObjectName,
        _total_size: u64,
        _mime: &'a MimeType,
    ) -> ProviderFuture<'a, Box<dyn UploadSession>> {
        Self::unreachable()
    }

    fn resume_upload(&self, _token: &UploadToken) -> ProviderFuture<'_, Box<dyn UploadSession>> {
        Self::unreachable()
    }

    fn open_download(
        &self,
        _object_id: &ProviderObjectId,
        _range: Option<ByteRange>,
    ) -> ProviderFuture<'_, Box<dyn DownloadBody>> {
        Self::unreachable()
    }

    fn find_by_name(
        &self,
        _location_id: &ProviderObjectId,
        _name: &ObjectName,
    ) -> ProviderFuture<'_, Vec<ObjectInfo>> {
        Self::unreachable()
    }

    fn stat(&self, _object_id: &ProviderObjectId) -> ProviderFuture<'_, ObjectInfo> {
        Self::unreachable()
    }

    fn list_page<'a>(
        &'a self,
        _location_id: &'a ProviderObjectId,
        _request: &'a PageRequest,
        _cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, ListPage> {
        Self::unreachable()
    }

    fn delete_object(&self, _object_id: &ProviderObjectId) -> ProviderFuture<'_, ()> {
        Self::unreachable()
    }

    fn revoke(&self) -> ProviderFuture<'_, ()> {
        Self::unreachable()
    }
}

fn account_id() -> AccountId {
    AccountId::from_uuid(Uuid::from_u128(7))
}

fn record() -> AccountRecord {
    AccountRecord {
        account_id: account_id(),
        provider: ProviderId::Gdrive,
        display_identifier: "person@example.com".to_owned(),
        role: AccountRole::Secondary,
        status: AccountStatus::Disconnected,
        total_capacity_bytes: None,
        used_capacity_bytes: None,
        provider_references: HashMap::new(),
    }
}

fn runtime_with(provider: Arc<dyn StorageProvider>) -> BTreeMap<AccountId, AccountRuntime> {
    let mut accounts = BTreeMap::new();
    accounts.insert(
        account_id(),
        AccountRuntime {
            record: record(),
            provider: Some(provider),
            locations: LocationIds::default(),
        },
    );
    accounts
}

#[test]
fn display_identifiers_compare_by_nfc_and_unicode_case() {
    assert!(same_display_identifier("Cafe\u{301}@Example.com", "Café@example.com"));
    assert!(same_display_identifier("Ä@example.com", "ä@example.com"));
    assert!(!same_display_identifier("a@example.com", "b@example.com"));
}

#[test]
fn display_identifiers_compare_by_case_folding_not_simple_lowercase() {
    // The German sharp s casefolds to "ss", so these must match even though
    // simple lowercase would leave "straße" distinct from "strasse".
    assert!(same_display_identifier("Straße@example.com", "STRASSE@example.com"));
    // Greek sigma has a final form ς that casefolds to σ.
    assert!(same_display_identifier("ΣΕΡ@example.com", "σερ@example.com"));
    assert!(same_display_identifier("Σερ@example.com", "σερ@example.com"));
}

#[test]
fn a_failed_reconnect_restores_the_previous_runtime_provider() {
    let previous: Arc<dyn StorageProvider> = Arc::new(NoopProvider);
    let installed: Arc<dyn StorageProvider> = Arc::new(NoopProvider);
    let snapshot: RuntimeSnapshot =
        (Some(Arc::clone(&previous)), LocationIds::default(), Some(record()));
    let mut accounts = runtime_with(Arc::clone(&installed));

    rollback_reconnect_runtime(&mut accounts, account_id(), Some(snapshot));

    let runtime = accounts.get(&account_id()).expect("runtime");
    let restored = runtime.provider.as_ref().expect("previous provider restored");
    assert!(Arc::ptr_eq(restored, &previous));
    assert!(!Arc::ptr_eq(restored, &installed));
}

#[test]
fn a_failed_reconnect_without_a_previous_runtime_uninstalls_the_new_provider() {
    let installed: Arc<dyn StorageProvider> = Arc::new(NoopProvider);
    let mut accounts = runtime_with(Arc::clone(&installed));

    rollback_reconnect_runtime(&mut accounts, account_id(), None);

    let runtime = accounts.get(&account_id()).expect("runtime");
    assert!(runtime.provider.is_none());
}
