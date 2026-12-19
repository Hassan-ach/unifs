use std::cmp::Ordering;
use std::collections::HashSet;

use provider_api::ObjectInfo;
use types::{ProviderObjectId, ProviderTimestamp, Timestamp};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrphanCandidate {
    pub object: ObjectInfo,
    pub age_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OrphanPlan {
    pub candidates: Vec<OrphanCandidate>,
    pub deferred: Vec<ObjectInfo>,
}

#[must_use]
pub fn plan_orphan_scan(
    listed: &[ObjectInfo],
    referenced: &HashSet<ProviderObjectId>,
    now: Timestamp,
    safety_window_ms: u64,
) -> OrphanPlan {
    let mut candidates = Vec::new();
    let mut deferred = Vec::new();

    for object in listed {
        let Reference::Unreferenced = reference(object, referenced) else {
            continue;
        };
        match age_ms(&object.created_at, now) {
            Some(age) if age >= safety_window_ms => {
                candidates.push(OrphanCandidate { object: object.clone(), age_ms: age });
            }
            _ => deferred.push(object.clone()),
        }
    }

    candidates.sort_by(|left, right| compare_objects(&left.object, &right.object));
    deferred.sort_by(compare_objects);

    OrphanPlan { candidates, deferred }
}

enum Reference {
    Referenced,
    Unreferenced,
    Unparseable,
}

fn reference(object: &ObjectInfo, referenced: &HashSet<ProviderObjectId>) -> Reference {
    match ProviderObjectId::parse_bytes(&object.provider_object_id) {
        Ok(id) if referenced.contains(&id) => Reference::Referenced,
        Ok(_) => Reference::Unreferenced,
        Err(_) => Reference::Unparseable,
    }
}

fn age_ms(created: &ProviderTimestamp, now: Timestamp) -> Option<u64> {
    let created = created.parsed_unix_ms?;
    let age = now.unix_ms.checked_sub(created)?;
    u64::try_from(age).ok()
}

fn compare_objects(left: &ObjectInfo, right: &ObjectInfo) -> Ordering {
    left.created_at
        .cmp(&right.created_at)
        .then_with(|| left.name.cmp(&right.name))
        .then_with(|| left.provider_object_id.cmp(&right.provider_object_id))
}
