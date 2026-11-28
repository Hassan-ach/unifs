use std::cmp::Ordering;

use unifs_provider_api::ObjectInfo;
use unifs_vault::EnvelopeObjectName;

use unifs_types::{EnvelopeRevision, KeyVersion};

use crate::error::Error;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvelopeCandidate {
    pub name: EnvelopeObjectName,
    pub object: ObjectInfo,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvelopeLost {
    pub winner: EnvelopeCandidate,
    pub delete_object_id: Vec<u8>,
    pub retry_revision: EnvelopeRevision,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnvelopeResolution {
    Won { revision: EnvelopeRevision },
    Lost(EnvelopeLost),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnvelopeHead {
    pub revision: EnvelopeRevision,
    pub key_version: KeyVersion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommitVerification {
    Current,
    ReencryptAndReupload { key_version: KeyVersion },
}

pub fn envelope_candidate(object: &ObjectInfo) -> Result<EnvelopeCandidate, Error> {
    let text = std::str::from_utf8(&object.name).map_err(|_| Error::name_envelope())?;
    let name = EnvelopeObjectName::parse(text).map_err(|_| Error::name_envelope())?;
    Ok(EnvelopeCandidate { name, object: object.clone() })
}

#[must_use]
pub fn select_envelope(candidates: &[EnvelopeCandidate]) -> Option<EnvelopeCandidate> {
    let highest = candidates.iter().map(|candidate| candidate.name.revision()).max()?;
    candidates
        .iter()
        .filter(|candidate| candidate.name.revision() == highest)
        .min_by(|left, right| compare_same_revision(left, right))
        .cloned()
}

pub fn resolve_envelope_race(
    local: &EnvelopeCandidate,
    listed: &[EnvelopeCandidate],
) -> Result<EnvelopeResolution, Error> {
    let local_is_listed = listed.iter().any(|candidate| same_object(candidate, local));
    if !local_is_listed {
        return Err(Error::envelope_missing());
    }

    let winner = select_envelope(listed).ok_or_else(Error::envelope_missing)?;

    if same_object(&winner, local) {
        return Ok(EnvelopeResolution::Won { revision: local.name.revision() });
    }

    let retry_revision = winner
        .name
        .revision()
        .0
        .checked_add(1)
        .map(EnvelopeRevision)
        .ok_or_else(Error::envelope_overflow)?;

    Ok(EnvelopeResolution::Lost(EnvelopeLost {
        winner,
        delete_object_id: local.object.provider_object_id.clone(),
        retry_revision,
    }))
}

#[must_use]
pub fn verify_commit(published: &EnvelopeHead, observed: &EnvelopeHead) -> CommitVerification {
    if published.key_version == observed.key_version {
        CommitVerification::Current
    } else {
        CommitVerification::ReencryptAndReupload { key_version: observed.key_version }
    }
}

fn same_object(left: &EnvelopeCandidate, right: &EnvelopeCandidate) -> bool {
    left.name == right.name && left.object.provider_object_id == right.object.provider_object_id
}

fn compare_same_revision(left: &EnvelopeCandidate, right: &EnvelopeCandidate) -> Ordering {
    left.object
        .created_at
        .cmp(&right.object.created_at)
        .then_with(|| left.object.provider_object_id.cmp(&right.object.provider_object_id))
}
