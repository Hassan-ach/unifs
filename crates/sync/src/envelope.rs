use std::cmp::Ordering;

use provider_api::ObjectInfo;
use vault::EnvelopeObjectName;

use types::{EnvelopeRevision, KeyVersion};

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

#[must_use]
pub fn verify_commit(published: &EnvelopeHead, observed: &EnvelopeHead) -> CommitVerification {
    if published.key_version == observed.key_version {
        CommitVerification::Current
    } else {
        CommitVerification::ReencryptAndReupload { key_version: observed.key_version }
    }
}

fn compare_same_revision(left: &EnvelopeCandidate, right: &EnvelopeCandidate) -> Ordering {
    left.object
        .created_at
        .cmp(&right.object.created_at)
        .then_with(|| left.object.provider_object_id.cmp(&right.object.provider_object_id))
}
