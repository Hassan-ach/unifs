use protocol::RecoveryKeySet;

use crate::state::Failure;

pub struct RecoveryKeys {
    keys: RecoveryKeySet,
    /// Create/rotate handoffs acknowledge with `Done`; regeneration and
    /// recovery unlock confirm that old copies may be deleted.
    acknowledgment: bool,
    confirming: bool,
    failure: Option<Failure>,
}

impl RecoveryKeys {
    pub fn new(keys: RecoveryKeySet) -> Self {
        Self { keys, acknowledgment: false, confirming: false, failure: None }
    }

    pub fn acknowledgment(keys: RecoveryKeySet) -> Self {
        Self { keys, acknowledgment: true, confirming: false, failure: None }
    }

    pub fn is_acknowledgment(&self) -> bool {
        self.acknowledgment
    }

    pub fn keys(&self) -> &RecoveryKeySet {
        &self.keys
    }

    pub fn is_confirming(&self) -> bool {
        self.confirming
    }

    pub fn begin_confirm(&mut self) {
        self.confirming = true;
        self.failure = None;
    }

    pub fn finish(&mut self) {
        self.confirming = false;
    }

    pub fn fail(&mut self, failure: Failure) {
        self.confirming = false;
        self.failure = Some(failure);
    }

    pub fn failure(&self) -> Option<&Failure> {
        self.failure.as_ref()
    }
}
