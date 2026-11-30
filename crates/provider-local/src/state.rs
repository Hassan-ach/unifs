use std::ops::{Deref, DerefMut};
use std::path::PathBuf;
use std::sync::{Arc, MutexGuard};

use provider_api::{
    validate_upload_token, Clock, DisplayIdentifier, Error, LocationKind, ObjectInfo,
    ProviderChecksumAlg, ProviderHash, ProviderObjectId, ProviderTimestamp, QuotaState,
    UploadToken,
};

use crate::faults::Arm;

pub(crate) fn md5_checksum(bytes: &[u8]) -> ProviderHash {
    use md5::{Digest, Md5};
    let mut hasher = Md5::new();
    hasher.update(bytes);
    let digest: [u8; 16] = hasher.finalize().into();
    ProviderHash { algorithm: ProviderChecksumAlg::Md5, digest: digest.to_vec() }
}

pub(crate) fn credential_bytes(number: u64) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(9);
    bytes.push(1);
    bytes.extend_from_slice(&number.to_be_bytes());
    bytes
}

pub(crate) fn parse_credential(bytes: &[u8]) -> Option<u64> {
    let (version, counter) = bytes.split_first()?;
    if *version != 1 || counter.len() != 8 {
        return None;
    }
    let mut array = [0u8; 8];
    array.copy_from_slice(counter);
    Some(u64::from_be_bytes(array))
}

pub(crate) fn location_name(kind: LocationKind) -> &'static [u8] {
    match kind {
        LocationKind::Data => b"data",
        LocationKind::Vault => b"vault",
        LocationKind::Recovery => b"recovery",
    }
}

pub(crate) const ROOT_NAME: &[u8] = b"unifs";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StoredKind {
    Folder,
    File,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct StoredObject {
    pub(crate) info: ObjectInfo,
    pub(crate) parent: Option<String>,
    pub(crate) kind: StoredKind,
    pub(crate) bytes: Vec<u8>,
}

pub(crate) struct StoredSession {
    pub(crate) token: Vec<u8>,
    pub(crate) location: String,
    pub(crate) name: Vec<u8>,
    pub(crate) total_size: u64,
    pub(crate) confirmed: u64,
    pub(crate) buffer: Vec<u8>,
}

pub(crate) struct Account {
    pub(crate) number: u64,
    pub(crate) display_identifier: DisplayIdentifier,
    pub(crate) credentials: Vec<u8>,

    pub(crate) alignment: u64,
    pub(crate) range_reads: bool,

    pub(crate) quota: QuotaState,
    pub(crate) pin_sum: u64,
    pub(crate) object_counter: u64,
    pub(crate) session_counter: u64,
    pub(crate) objects: Vec<StoredObject>,
    pub(crate) sessions: Vec<StoredSession>,

    pub(crate) fail_after_upload: Option<u64>,

    pub(crate) fail_after_download: Option<u64>,

    pub(crate) issued_page_tokens: Vec<String>,

    pub(crate) revoked: bool,

    pub(crate) armed: Option<Arm>,

    pub(crate) download_opens: Vec<(String, Option<provider_api::ByteRange>)>,
}

impl Account {
    pub(crate) fn matches_credentials(&self, bytes: &[u8]) -> bool {
        self.credentials.as_slice() == bytes
    }

    pub(crate) fn take_staged_arm(&mut self, operation: &str) -> Option<Error> {
        let arm = self.armed.as_mut()?;
        if arm.operation != operation {
            return None;
        }
        let skip = arm.staged_skip?;
        if skip > 0 {
            arm.staged_skip = Some(skip - 1);
            return None;
        }
        Some(arm.error.clone())
    }

    pub(crate) fn object_sum(&self) -> u64 {
        self.objects.iter().map(|stored| stored.info.size).sum()
    }

    pub(crate) fn set_quota(&mut self, quota: QuotaState) {
        self.pin_sum = match quota {
            QuotaState::Unknown { used_bytes: None } => 0,
            _ => self.object_sum(),
        };
        self.quota = quota;
    }

    pub(crate) fn reported_quota(&self) -> QuotaState {
        let current = self.object_sum();
        let moved = |used: u64| used.saturating_add(current).saturating_sub(self.pin_sum);
        match self.quota {
            QuotaState::Finite { total_bytes, used_bytes } => {
                QuotaState::Finite { total_bytes, used_bytes: moved(used_bytes) }
            }
            QuotaState::Unlimited { used_bytes } => {
                QuotaState::Unlimited { used_bytes: moved(used_bytes) }
            }
            QuotaState::Unknown { used_bytes: None } => QuotaState::Unknown { used_bytes: None },
            QuotaState::Unknown { used_bytes: Some(used) } => {
                QuotaState::Unknown { used_bytes: Some(moved(used)) }
            }
        }
    }

    pub(crate) fn quota_allows(&self, declared_total: u64) -> Result<(), Error> {
        let QuotaState::Finite { total_bytes, used_bytes } = self.reported_quota() else {
            return Ok(());
        };
        if used_bytes.saturating_add(declared_total) > total_bytes {
            return Err(Error::quota_exceeded(None));
        }
        Ok(())
    }

    fn next_object_id(&mut self) -> String {
        self.object_counter = self.object_counter.saturating_add(1);
        format!("m{}", self.object_counter)
    }

    pub(crate) fn next_session_token(&mut self) -> Result<UploadToken, Error> {
        self.session_counter = self.session_counter.saturating_add(1);
        let mut bytes = Vec::with_capacity(17);
        bytes.push(1);
        bytes.extend_from_slice(&self.number.to_be_bytes());
        bytes.extend_from_slice(&self.session_counter.to_be_bytes());
        validate_upload_token(&bytes).map_err(|_| Error::internal())
    }

    pub(crate) fn object_info(&self, id: &str) -> Option<&ObjectInfo> {
        self.objects
            .iter()
            .find(|stored| stored.info.provider_object_id.as_slice() == id.as_bytes())
            .map(|stored| &stored.info)
    }

    pub(crate) fn is_folder(&self, id: &str) -> bool {
        self.objects.iter().any(|stored| {
            stored.kind == StoredKind::Folder
                && stored.info.provider_object_id.as_slice() == id.as_bytes()
        })
    }

    pub(crate) fn session(&self, token: &[u8]) -> Option<&StoredSession> {
        self.sessions.iter().find(|session| session.token.as_slice() == token)
    }

    pub(crate) fn session_mut(&mut self, token: &[u8]) -> Option<&mut StoredSession> {
        self.sessions.iter_mut().find(|session| session.token.as_slice() == token)
    }

    pub(crate) fn sort_by_find_key(items: &mut [ObjectInfo]) {
        items.sort_by(|left, right| {
            (&left.created_at, left.name.as_slice(), left.provider_object_id.as_slice()).cmp(&(
                &right.created_at,
                right.name.as_slice(),
                right.provider_object_id.as_slice(),
            ))
        });
    }

    pub(crate) fn children(&self, parent: Option<&str>, name: &[u8]) -> Vec<ObjectInfo> {
        self.objects
            .iter()
            .filter(|stored| {
                stored.parent.as_deref() == parent && stored.info.name.as_slice() == name
            })
            .map(|stored| stored.info.clone())
            .collect()
    }

    pub(crate) fn children_of(&self, parent: &str) -> Vec<ObjectInfo> {
        self.objects
            .iter()
            .filter(|stored| stored.parent.as_deref() == Some(parent))
            .map(|stored| stored.info.clone())
            .collect()
    }

    pub(crate) fn create_folder(
        &mut self,
        parent: Option<String>,
        name: &[u8],
        created_at: ProviderTimestamp,
    ) -> Result<ProviderObjectId, Error> {
        let id = self.next_object_id();
        let object_id = ProviderObjectId::new(id).map_err(|_| Error::object_id_invalid())?;
        let info = ObjectInfo {
            provider_object_id: object_id.as_str().as_bytes().to_vec(),
            name: name.to_vec(),
            size: 0,
            created_at: created_at.clone(),
            modified_at: created_at,
            checksum: None,
        };
        self.objects.push(StoredObject {
            info,
            parent,
            kind: StoredKind::Folder,
            bytes: Vec::new(),
        });
        Ok(object_id)
    }

    pub(crate) fn create_file(
        &mut self,
        parent: String,
        name: &[u8],
        total_size: u64,
        stamp: ProviderTimestamp,
        checksum: ProviderHash,
        bytes: Vec<u8>,
    ) -> Result<ObjectInfo, Error> {
        let id = self.next_object_id();
        let object_id = ProviderObjectId::new(id).map_err(|_| Error::object_id_invalid())?;
        let info = ObjectInfo {
            provider_object_id: object_id.as_str().as_bytes().to_vec(),
            name: name.to_vec(),
            size: total_size,
            created_at: stamp.clone(),
            modified_at: stamp,
            checksum: Some(checksum),
        };
        self.objects.push(StoredObject {
            info: info.clone(),
            parent: Some(parent),
            kind: StoredKind::File,
            bytes,
        });
        Ok(info)
    }
}

pub(crate) struct FactoryState {
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) alignment: u64,
    pub(crate) range_reads: bool,
    pub(crate) initial_quota: QuotaState,
    pub(crate) account_counter: u64,
    pub(crate) accounts: Vec<Account>,

    pub(crate) authorize_arm: Option<Arm>,

    pub(crate) authorize_delay_ms: u64,
    pub(crate) sleeper: Option<Arc<dyn crate::sleeper::Sleeper>>,
    pub(crate) persist: Option<PathBuf>,
    pub(crate) store: Option<Arc<crate::object_store::ObjectStore>>,
    pub(crate) persist_failure: Option<String>,
    pub(crate) persist_reporter: Arc<dyn crate::diagnostics::PersistReporter>,
}

pub(crate) struct StateGuard<'a> {
    guard: MutexGuard<'a, FactoryState>,
    dirty: bool,
}

impl<'a> StateGuard<'a> {
    pub(crate) fn new(guard: MutexGuard<'a, FactoryState>) -> Self {
        Self { guard, dirty: false }
    }
}

impl Deref for StateGuard<'_> {
    type Target = FactoryState;

    fn deref(&self) -> &Self::Target {
        &self.guard
    }
}

impl DerefMut for StateGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.dirty = true;
        &mut self.guard
    }
}

impl Drop for StateGuard<'_> {
    fn drop(&mut self) {
        if !self.dirty {
            return;
        }
        let Some(path) = self.guard.persist.clone() else {
            return;
        };
        let encoded = match self.guard.store.as_ref() {
            Some(_) => crate::persist::encode_metadata(&self.guard),
            None => crate::persist::encode(&self.guard),
        };
        let failure = match encoded {
            Err(error) => Some(format!("mock state could not be encoded: {}", error.code())),
            Ok(bytes) => match crate::persist::write_atomic(&path, &bytes) {
                Ok(()) => None,
                Err(error) => Some(format!(
                    "mock state could not be persisted to {}: {error}",
                    path.display()
                )),
            },
        };
        match failure {
            Some(message) => {
                self.guard.persist_reporter.report(&message);
                self.guard.persist_failure = Some(message);
            }
            None => self.guard.persist_failure = None,
        }
    }
}

impl FactoryState {
    pub(crate) fn account_mut(&mut self, number: u64) -> Option<&mut Account> {
        self.accounts.iter_mut().find(|account| account.number == number)
    }

    pub(crate) fn account_mut_by_credentials(
        &mut self,
        credentials: &[u8],
    ) -> Option<&mut Account> {
        self.accounts.iter_mut().find(|account| account.matches_credentials(credentials))
    }
}
