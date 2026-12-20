use std::fmt;

use support::Rng;
use types::{EnvelopeRevision, LookupId, VaultRevision};

use crate::error::Error;

const REVISION_DIGITS: usize = 20;
const SUFFIX_BYTES: usize = 4;
const SUFFIX_DIGITS: usize = 8;
const RECOVERY_DIGITS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EnvelopeObjectName {
    revision: EnvelopeRevision,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SnapshotObjectName {
    revision: VaultRevision,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChangeRecordName {
    revision: VaultRevision,
    suffix: [u8; SUFFIX_BYTES],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum VaultObjectKind {
    Envelope,
    Snapshot,
    ChangeRecord,
    RecoveryCopy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum VaultObjectName {
    Envelope(EnvelopeObjectName),
    Snapshot(SnapshotObjectName),
    ChangeRecord(ChangeRecordName),
    RecoveryCopy(LookupId),
}

impl EnvelopeObjectName {
    #[must_use]
    pub fn new(revision: EnvelopeRevision) -> Self {
        Self { revision }
    }

    #[must_use]
    pub fn revision(&self) -> EnvelopeRevision {
        self.revision
    }

    pub fn parse(text: &str) -> Result<Self, Error> {
        let digits = text.strip_prefix("envelope-").ok_or_else(Error::name_unknown)?;
        let revision = parse_revision(digits)?;
        Ok(Self { revision: EnvelopeRevision(revision) })
    }

    pub fn open(
        &self,
        password: &[u8],
        object: &[u8],
        limits: &crypto::Argon2Limits,
    ) -> Result<crypto::OpenedEnvelope, crypto::Error> {
        let opened = crypto::open_envelope(password, object, limits)?;
        if opened.revision() != self.revision {
            return Err(crypto::Error::EnvelopeShape);
        }
        Ok(opened)
    }
}

impl SnapshotObjectName {
    #[must_use]
    pub fn new(revision: VaultRevision) -> Self {
        Self { revision }
    }

    #[must_use]
    pub fn revision(&self) -> VaultRevision {
        self.revision
    }

    pub fn parse(text: &str) -> Result<Self, Error> {
        let digits = text.strip_prefix("snapshot-").ok_or_else(Error::name_unknown)?;
        let revision = parse_revision(digits)?;
        Ok(Self { revision: VaultRevision(revision) })
    }
}

impl ChangeRecordName {
    pub fn new(revision: VaultRevision, rng: &mut impl Rng) -> Result<Self, Error> {
        let mut suffix = [0u8; SUFFIX_BYTES];
        rng.fill_bytes(&mut suffix).map_err(|_| Error::rng_entropy())?;
        Ok(Self { revision, suffix })
    }

    #[must_use]
    pub fn from_suffix(revision: VaultRevision, suffix: [u8; SUFFIX_BYTES]) -> Self {
        Self { revision, suffix }
    }

    #[must_use]
    pub fn revision(&self) -> VaultRevision {
        self.revision
    }

    #[must_use]
    pub fn suffix_bytes(&self) -> [u8; SUFFIX_BYTES] {
        self.suffix
    }

    #[must_use]
    pub fn suffix_hex(&self) -> String {
        self.suffix.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    pub fn parse(text: &str) -> Result<Self, Error> {
        let rest = text.strip_prefix("change-").ok_or_else(Error::name_unknown)?;
        let (digits, suffix_text) = rest.split_once('-').ok_or_else(Error::name_suffix)?;
        let revision = VaultRevision(parse_revision(digits)?);
        let suffix = parse_suffix(suffix_text)?;
        Ok(Self { revision, suffix })
    }
}

impl VaultObjectName {
    pub fn parse(text: &str) -> Result<Self, Error> {
        if text.starts_with("envelope-") {
            return EnvelopeObjectName::parse(text).map(Self::Envelope);
        }
        if text.starts_with("snapshot-") {
            return SnapshotObjectName::parse(text).map(Self::Snapshot);
        }
        if text.starts_with("change-") {
            return ChangeRecordName::parse(text).map(Self::ChangeRecord);
        }
        if text.len() == RECOVERY_DIGITS && text.as_bytes().iter().all(|byte| is_lower_hex(*byte)) {
            let lookup = LookupId::parse_hex(text).map_err(|_| Error::name_unknown())?;
            return Ok(Self::RecoveryCopy(lookup));
        }
        Err(Error::name_unknown())
    }

    #[must_use]
    pub fn kind(&self) -> VaultObjectKind {
        match self {
            Self::Envelope(_) => VaultObjectKind::Envelope,
            Self::Snapshot(_) => VaultObjectKind::Snapshot,
            Self::ChangeRecord(_) => VaultObjectKind::ChangeRecord,
            Self::RecoveryCopy(_) => VaultObjectKind::RecoveryCopy,
        }
    }
}

impl fmt::Display for EnvelopeObjectName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "envelope-{:020}", self.revision.0)
    }
}

impl fmt::Display for SnapshotObjectName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "snapshot-{:020}", self.revision.0)
    }
}

impl fmt::Display for ChangeRecordName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "change-{:020}-{}", self.revision.0, self.suffix_hex())
    }
}

impl fmt::Display for VaultObjectName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Envelope(name) => name.fmt(formatter),
            Self::Snapshot(name) => name.fmt(formatter),
            Self::ChangeRecord(name) => name.fmt(formatter),
            Self::RecoveryCopy(lookup) => formatter.write_str(&lookup.to_lower_hex()),
        }
    }
}

fn parse_revision(digits: &str) -> Result<u64, Error> {
    if digits.len() != REVISION_DIGITS
        || !digits.as_bytes().iter().all(|byte| byte.is_ascii_digit())
    {
        return Err(Error::name_revision());
    }
    digits.parse::<u64>().map_err(|_| Error::name_revision())
}

fn parse_suffix(text: &str) -> Result<[u8; SUFFIX_BYTES], Error> {
    if text.len() != SUFFIX_DIGITS {
        return Err(Error::name_suffix());
    }
    let mut suffix = [0u8; SUFFIX_BYTES];
    for (index, pair) in text.as_bytes().chunks_exact(2).enumerate() {
        let high =
            pair.first().and_then(|byte| hex_nibble(*byte)).ok_or_else(Error::name_suffix)?;
        let low = pair.get(1).and_then(|byte| hex_nibble(*byte)).ok_or_else(Error::name_suffix)?;
        let slot = suffix.get_mut(index).ok_or_else(Error::name_suffix)?;
        *slot = (high << 4) | low;
    }
    Ok(suffix)
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

fn is_lower_hex(byte: u8) -> bool {
    byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
}
