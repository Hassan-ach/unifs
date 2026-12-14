use serde::{Deserialize, Serialize};
use types::RequestId;

use crate::bus::QueryReply;
use crate::command::CommandEnvelope;
use crate::event::{GlobalEvent, RequestEvent};
use crate::query::Query;

pub const WIRE_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WireEnvelope<T> {
    pub version: u32,
    pub body: T,
}

impl<T> WireEnvelope<T> {
    pub fn new(body: T) -> Self {
        Self { version: WIRE_VERSION, body }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "message", content = "payload")]
pub enum UiToCore {
    Auth { token: String },
    Submit { correlation: u64, envelope: CommandEnvelope },
    Query { correlation: u64, query: Query },
    Ping,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "message", content = "payload")]
pub enum CoreToUi {
    RequestEvent { request_id: RequestId, event: RequestEvent },
    QueryReply { correlation: u64, reply: QueryReply },
    GlobalEvent(GlobalEvent),
    OpenUrl { url: String },
    Error { message: String },
    Pong,
}
