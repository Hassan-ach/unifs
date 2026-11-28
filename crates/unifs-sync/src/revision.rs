use std::cmp::Ordering;

use unifs_provider_api::ObjectInfo;
use unifs_vault::ChangeRecordName;

use unifs_types::VaultRevision;

use crate::error::Error;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevisionCandidate {
    pub name: ChangeRecordName,
    pub object: ObjectInfo,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LostRecord {
    pub winner: RevisionCandidate,
    pub delete_object_id: Vec<u8>,
    pub retry_revision: VaultRevision,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RevisionResolution {
    Won { name: ChangeRecordName },
    Lost(LostRecord),
}

pub fn change_record_candidate(object: &ObjectInfo) -> Result<RevisionCandidate, Error> {
    let text = std::str::from_utf8(&object.name).map_err(|_| Error::name_change())?;
    let name = ChangeRecordName::parse(text).map_err(|_| Error::name_change())?;
    Ok(RevisionCandidate { name, object: object.clone() })
}

#[must_use]
pub fn select_revision_winner(
    candidates: &[RevisionCandidate],
    revision: VaultRevision,
) -> Option<RevisionCandidate> {
    candidates
        .iter()
        .filter(|candidate| candidate.name.revision() == revision)
        .min_by(|left, right| compare_candidates(left, right))
        .cloned()
}

pub fn resolve_revision_race(
    local: &RevisionCandidate,
    listed: &[RevisionCandidate],
) -> Result<RevisionResolution, Error> {
    let local_is_listed = listed.iter().any(|candidate| same_object(candidate, local));
    if !local_is_listed {
        return Err(Error::revision_missing());
    }

    let winner = select_revision_winner(listed, local.name.revision())
        .ok_or_else(Error::revision_missing)?;

    if same_object(&winner, local) {
        return Ok(RevisionResolution::Won { name: local.name });
    }

    let retry_revision = winner
        .name
        .revision()
        .0
        .checked_add(1)
        .map(VaultRevision)
        .ok_or_else(Error::revision_overflow)?;

    Ok(RevisionResolution::Lost(LostRecord {
        winner,
        delete_object_id: local.object.provider_object_id.clone(),
        retry_revision,
    }))
}

fn same_object(left: &RevisionCandidate, right: &RevisionCandidate) -> bool {
    left.name == right.name && left.object.provider_object_id == right.object.provider_object_id
}

fn compare_candidates(left: &RevisionCandidate, right: &RevisionCandidate) -> Ordering {
    left.object
        .created_at
        .cmp(&right.object.created_at)
        .then_with(|| left.name.suffix_bytes().cmp(&right.name.suffix_bytes()))
        .then_with(|| left.object.provider_object_id.cmp(&right.object.provider_object_id))
}
