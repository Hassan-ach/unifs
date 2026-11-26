//! In-memory state owned by one factory (spec §3, §5.2, §5.5).

use std::sync::Arc;

use unifs_provider_api::{
    Clock, DisplayIdentifier, Error, LocationKind, ObjectInfo, ProviderObjectId, ProviderTimestamp,
    QuotaState,
};

/// 9 bytes: version and account counter (spec §5.2).
pub(crate) fn credential_bytes(number: u64) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(9);
    bytes.push(1);
    bytes.extend_from_slice(&number.to_be_bytes());
    bytes
}

/// Parses a version-1 credential into its account counter (spec §5.6).
pub(crate) fn parse_credential(bytes: &[u8]) -> Option<u64> {
    let (version, counter) = bytes.split_first()?;
    if *version != 1 || counter.len() != 8 {
        return None;
    }
    let mut array = [0u8; 8];
    array.copy_from_slice(counter);
    Some(u64::from_be_bytes(array))
}

/// Managed root name and the three kind names (spec §5.4).
pub(crate) fn location_name(kind: LocationKind) -> &'static [u8] {
    match kind {
        LocationKind::Data => b"data",
        LocationKind::Vault => b"vault",
        LocationKind::Recovery => b"recovery",
    }
}

pub(crate) const ROOT_NAME: &[u8] = b"unifs";

/// A visible folder or finished file (spec §3, §5.4).
#[allow(dead_code)] // `bytes` is read by the upload micro-feature (spec §11 item 8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StoredObject {
    pub(crate) info: ObjectInfo,
    pub(crate) parent: Option<String>,
    pub(crate) bytes: Vec<u8>,
}

/// One successful authorize result (spec §3, §6.2).
pub(crate) struct Account {
    pub(crate) number: u64,
    pub(crate) display_identifier: DisplayIdentifier,
    pub(crate) credentials: Vec<u8>,
    pub(crate) quota: QuotaState,
    pub(crate) object_counter: u64,
    pub(crate) objects: Vec<StoredObject>,
}

impl Account {
    pub(crate) fn matches_credentials(&self, bytes: &[u8]) -> bool {
        self.credentials.as_slice() == bytes
    }

    fn next_object_id(&mut self) -> String {
        self.object_counter = self.object_counter.saturating_add(1);
        format!("m{}", self.object_counter)
    }

    pub(crate) fn object_info(&self, id: &str) -> Option<&ObjectInfo> {
        self.objects
            .iter()
            .find(|stored| stored.info.provider_object_id.as_slice() == id.as_bytes())
            .map(|stored| &stored.info)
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
        self.objects.push(StoredObject { info, parent, bytes: Vec::new() });
        Ok(object_id)
    }
}

/// Factory-wide mutable state behind one lock (spec §6.1).
pub(crate) struct FactoryState {
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) alignment: u64,
    pub(crate) range_reads: bool,
    pub(crate) initial_quota: QuotaState,
    pub(crate) account_counter: u64,
    pub(crate) accounts: Vec<Account>,
}

impl FactoryState {
    pub(crate) fn account(&self, number: u64) -> Option<&Account> {
        self.accounts.iter().find(|account| account.number == number)
    }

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
