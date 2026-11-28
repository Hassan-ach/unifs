use crate::state::Failure;

#[derive(Default)]
pub struct Onboarding {
    connecting: bool,
    failure: Option<Failure>,
}

impl Onboarding {
    pub fn is_connecting(&self) -> bool {
        self.connecting
    }

    pub fn failure(&self) -> Option<&Failure> {
        self.failure.as_ref()
    }

    pub fn begin_connect(&mut self) {
        self.connecting = true;
        self.failure = None;
    }

    pub fn finish(&mut self) {
        self.connecting = false;
    }

    pub fn fail(&mut self, failure: Failure) {
        self.connecting = false;
        self.failure = Some(failure);
    }

    pub fn clear_failure(&mut self) {
        self.failure = None;
    }
}
