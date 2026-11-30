use types::EncryptionMode;

use gpui_kit::component::input::InputState;
use gpui_kit::Entity;

use crate::state::Failure;

#[derive(Default)]
pub struct Onboarding {
    connecting: bool,
    failure: Option<Failure>,
    notice: Option<&'static str>,
}

impl Onboarding {
    pub fn is_connecting(&self) -> bool {
        self.connecting
    }

    pub fn failure(&self) -> Option<&Failure> {
        self.failure.as_ref()
    }

    pub fn notice(&self) -> Option<&'static str> {
        self.notice
    }

    pub fn begin_connect(&mut self) {
        self.connecting = true;
        self.failure = None;
        self.notice = None;
    }

    pub fn finish(&mut self) {
        self.connecting = false;
        self.notice = None;
    }

    pub fn fail(&mut self, failure: Failure) {
        self.connecting = false;
        self.failure = Some(failure);
        self.notice = None;
    }

    pub fn cancelled(&mut self) {
        self.connecting = false;
        self.failure = None;
        self.notice = Some("Connection cancelled. Try again.");
    }

    pub fn clear_failure(&mut self) {
        self.failure = None;
    }
}

pub struct CreateVault {
    pub password: Entity<InputState>,
    pub confirm: Entity<InputState>,
    pub encryption_default: EncryptionMode,
    pub submitting: bool,
    pub mismatch: bool,
    pub failure: Option<Failure>,
}

impl CreateVault {
    pub fn new(
        password: Entity<InputState>,
        confirm: Entity<InputState>,
        encryption_default: EncryptionMode,
    ) -> Self {
        Self {
            password,
            confirm,
            encryption_default,
            submitting: false,
            mismatch: false,
            failure: None,
        }
    }
}
