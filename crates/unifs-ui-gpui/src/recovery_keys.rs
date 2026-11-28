use unifs_protocol::RecoveryKeySet;

use crate::state::Failure;

pub struct RecoveryKeys {
    keys: RecoveryKeySet,
    confirming: bool,
    failure: Option<Failure>,
}

impl RecoveryKeys {
    pub fn new(keys: RecoveryKeySet) -> Self {
        Self { keys, confirming: false, failure: None }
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
