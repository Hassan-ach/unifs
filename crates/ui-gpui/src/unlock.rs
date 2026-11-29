use gpui_kit::component::input::InputState;
use gpui_kit::Entity;

use crate::state::Failure;

pub struct Unlock {
    pub password: Entity<InputState>,
    pub submitting: bool,
    pub empty: bool,
    pub field_error: Option<&'static str>,
    pub failure: Option<Failure>,
}

impl Unlock {
    pub fn new(password: Entity<InputState>) -> Self {
        Self { password, submitting: false, empty: false, field_error: None, failure: None }
    }
}

pub struct RecoveryUnlock {
    pub recovery_key: Entity<InputState>,
    pub new_password: Entity<InputState>,
    pub confirm: Entity<InputState>,
    pub submitting: bool,
    pub empty_key: bool,
    pub empty_password: bool,
    pub mismatch: bool,
    pub key_error: Option<&'static str>,
    pub failure: Option<Failure>,
}

impl RecoveryUnlock {
    pub fn new(
        recovery_key: Entity<InputState>,
        new_password: Entity<InputState>,
        confirm: Entity<InputState>,
    ) -> Self {
        Self {
            recovery_key,
            new_password,
            confirm,
            submitting: false,
            empty_key: false,
            empty_password: false,
            mismatch: false,
            key_error: None,
            failure: None,
        }
    }

    pub fn reset_feedback(&mut self) {
        self.empty_key = false;
        self.empty_password = false;
        self.mismatch = false;
        self.key_error = None;
        self.failure = None;
    }
}
