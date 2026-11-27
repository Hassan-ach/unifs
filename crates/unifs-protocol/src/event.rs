use serde::{Deserialize, Serialize};

use crate::dto::Progress;
use crate::error::ErrorDto;
use crate::result::CommandResult;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "event", content = "payload")]
pub enum RequestEvent {
    Accepted,
    Progress(Progress),
    Completed(CommandResult),
    Failed(ErrorDto),
}

impl RequestEvent {
    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Completed(_) | Self::Failed(_))
    }
}
