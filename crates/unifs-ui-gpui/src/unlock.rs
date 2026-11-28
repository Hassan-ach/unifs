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
