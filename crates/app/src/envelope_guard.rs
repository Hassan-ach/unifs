use types::EnvelopeRevision;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct EnvelopeRevisionDecision {
    pub(crate) highest: EnvelopeRevision,
    pub(crate) lower_observed: bool,
}

pub(crate) fn decide_envelope_revision(
    stored: Option<EnvelopeRevision>,
    observed: EnvelopeRevision,
) -> EnvelopeRevisionDecision {
    match stored {
        Some(stored) if observed < stored => {
            EnvelopeRevisionDecision { highest: stored, lower_observed: true }
        }
        _ => EnvelopeRevisionDecision { highest: observed, lower_observed: false },
    }
}

pub(crate) fn record_envelope_revision(sync: &mut db::SyncState, observed: EnvelopeRevision) {
    let decision = decide_envelope_revision(sync.envelope_revision, observed);
    if decision.lower_observed {
        tracing::warn!(
            stored = decision.highest.0,
            observed = observed.0,
            "a lower envelope revision was observed"
        );
    }
    sync.envelope_revision = Some(decision.highest);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_device_records_the_first_observed_revision() {
        let decision = decide_envelope_revision(None, EnvelopeRevision(3));
        assert_eq!(decision.highest, EnvelopeRevision(3));
        assert!(!decision.lower_observed);
    }

    #[test]
    fn a_higher_revision_advances_and_a_lower_one_is_flagged() {
        let higher = decide_envelope_revision(Some(EnvelopeRevision(3)), EnvelopeRevision(5));
        assert_eq!(higher.highest, EnvelopeRevision(5));
        assert!(!higher.lower_observed);

        let lower = decide_envelope_revision(Some(EnvelopeRevision(3)), EnvelopeRevision(2));
        assert_eq!(lower.highest, EnvelopeRevision(3));
        assert!(lower.lower_observed);
    }

    #[test]
    fn the_recorded_revision_never_moves_backwards() {
        let mut sync = db::SyncState::default();
        for observed in [4, 2, 7, 5, 7, 1] {
            record_envelope_revision(&mut sync, EnvelopeRevision(observed));
            assert!(sync.envelope_revision.unwrap() >= EnvelopeRevision(observed));
        }
        assert_eq!(sync.envelope_revision, Some(EnvelopeRevision(7)));
    }
}
