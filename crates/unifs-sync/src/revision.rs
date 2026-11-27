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

fn compare_candidates(left: &RevisionCandidate, right: &RevisionCandidate) -> Ordering {
    left.object
        .created_at
        .cmp(&right.object.created_at)
        .then_with(|| left.name.suffix_bytes().cmp(&right.name.suffix_bytes()))
        .then_with(|| left.object.provider_object_id.cmp(&right.object.provider_object_id))
}
