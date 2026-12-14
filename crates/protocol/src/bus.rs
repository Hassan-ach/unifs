use std::fmt;

use async_broadcast::{Receiver as EventReceiver, TryRecvError as EventTryRecvError};
use async_channel::{bounded, unbounded, Receiver, Sender, TryRecvError, TrySendError};
use serde::{Deserialize, Serialize};

use crate::command::CommandEnvelope;
use crate::error::{ErrorDto, ProtocolError};
use crate::event::{GlobalEvent, RequestEvent};
use crate::query::{Query, QueryResult};
use crate::version::{ProtocolVersion, PROTOCOL_VERSION};

#[derive(Clone)]
pub struct RequestEventSender {
    sender: Sender<RequestEvent>,
}

impl RequestEventSender {
    pub fn new(sender: Sender<RequestEvent>) -> Self {
        Self { sender }
    }

    pub fn send(&self, event: RequestEvent) -> Result<(), ProtocolError> {
        self.sender.try_send(event).map_err(|_| ProtocolError::RequestStreamClosed)
    }

    pub fn is_closed(&self) -> bool {
        self.sender.is_closed()
    }
}

impl fmt::Debug for RequestEventSender {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("RequestEventSender").finish_non_exhaustive()
    }
}

#[derive(Clone, Debug)]
pub struct CommandRequest {
    envelope: CommandEnvelope,
    events: RequestEventSender,
}

impl CommandRequest {
    pub fn new(envelope: CommandEnvelope, events: RequestEventSender) -> Self {
        Self { envelope, events }
    }

    pub fn envelope(&self) -> &CommandEnvelope {
        &self.envelope
    }

    pub fn events(&self) -> &RequestEventSender {
        &self.events
    }

    pub fn into_parts(self) -> (CommandEnvelope, RequestEventSender) {
        (self.envelope, self.events)
    }
}

#[derive(Debug)]
pub struct CommandHandle {
    request_id: types::RequestId,
    events: Receiver<RequestEvent>,
}

impl CommandHandle {
    pub fn from_receiver(request_id: types::RequestId, receiver: Receiver<RequestEvent>) -> Self {
        Self { request_id, events: receiver }
    }

    pub fn request_id(&self) -> types::RequestId {
        self.request_id
    }

    pub fn try_next_event(&self) -> Result<Option<RequestEvent>, ProtocolError> {
        match self.events.try_recv() {
            Ok(event) => Ok(Some(event)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Closed) => Err(ProtocolError::RequestStreamClosed),
        }
    }

    pub fn event_receiver(&self) -> &Receiver<RequestEvent> {
        &self.events
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum QueryReply {
    Ok(QueryResult),
    Failed(ErrorDto),
}

pub struct QueryReplySender {
    sender: Sender<QueryReply>,
}

impl QueryReplySender {
    pub fn new(sender: Sender<QueryReply>) -> Self {
        Self { sender }
    }

    pub fn reply(self, result: QueryResult) -> Result<(), ProtocolError> {
        self.send(QueryReply::Ok(result))
    }

    pub fn fail(self, error: ErrorDto) -> Result<(), ProtocolError> {
        self.send(QueryReply::Failed(error))
    }

    pub fn is_closed(&self) -> bool {
        self.sender.is_closed()
    }

    fn send(self, reply: QueryReply) -> Result<(), ProtocolError> {
        self.sender.try_send(reply).map_err(|_| ProtocolError::QueryReplyClosed)
    }
}

impl fmt::Debug for QueryReplySender {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("QueryReplySender").finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub struct QueryEnvelope {
    query: Query,
    reply: QueryReplySender,
}

impl QueryEnvelope {
    pub fn new(query: Query, reply: QueryReplySender) -> Self {
        Self { query, reply }
    }

    pub fn query(&self) -> &Query {
        &self.query
    }

    pub fn into_parts(self) -> (Query, QueryReplySender) {
        (self.query, self.reply)
    }
}

#[derive(Debug)]
pub struct QueryHandle {
    reply: Receiver<QueryReply>,
}

impl QueryHandle {
    pub fn from_receiver(receiver: Receiver<QueryReply>) -> Self {
        Self { reply: receiver }
    }

    pub fn try_receive(&self) -> Result<Option<QueryReply>, ProtocolError> {
        match self.reply.try_recv() {
            Ok(reply) => Ok(Some(reply)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Closed) => Err(ProtocolError::QueryStreamClosed),
        }
    }

    pub fn reply_receiver(&self) -> &Receiver<QueryReply> {
        &self.reply
    }
}

#[derive(Clone)]
pub struct CoreHandle {
    commands: Sender<CommandRequest>,
    queries: Sender<QueryEnvelope>,
    events: EventReceiver<GlobalEvent>,
}

impl CoreHandle {
    pub fn new(
        commands: Sender<CommandRequest>,
        queries: Sender<QueryEnvelope>,
        events: EventReceiver<GlobalEvent>,
    ) -> Self {
        Self { commands, queries, events }
    }

    pub fn protocol_version(&self) -> ProtocolVersion {
        PROTOCOL_VERSION
    }

    pub fn submit(&self, envelope: CommandEnvelope) -> Result<CommandHandle, ProtocolError> {
        let request_id = envelope.request_id();
        let (events, event_receiver) = unbounded();
        let request = CommandRequest::new(envelope, RequestEventSender::new(events));
        match self.commands.try_send(request) {
            Ok(()) => Ok(CommandHandle { request_id, events: event_receiver }),
            Err(TrySendError::Full(_)) => Err(ProtocolError::CommandBusFull),
            Err(TrySendError::Closed(_)) => Err(ProtocolError::CommandBusClosed),
        }
    }

    pub fn query(&self, query: Query) -> Result<QueryHandle, ProtocolError> {
        let (reply, reply_receiver) = bounded(1);
        let envelope = QueryEnvelope::new(query, QueryReplySender::new(reply));
        match self.queries.try_send(envelope) {
            Ok(()) => Ok(QueryHandle { reply: reply_receiver }),
            Err(TrySendError::Full(_)) => Err(ProtocolError::QueryBusFull),
            Err(TrySendError::Closed(_)) => Err(ProtocolError::QueryBusClosed),
        }
    }

    pub fn try_next_event(&mut self) -> Result<Option<GlobalEvent>, ProtocolError> {
        match self.events.try_recv() {
            Ok(event) => Ok(Some(event)),
            Err(EventTryRecvError::Empty) => Ok(None),
            Err(EventTryRecvError::Closed) => Err(ProtocolError::EventStreamClosed),
            Err(EventTryRecvError::Overflowed(skipped)) => {
                Err(ProtocolError::EventStreamOverflowed { skipped })
            }
        }
    }

    pub fn event_receiver(&mut self) -> &mut EventReceiver<GlobalEvent> {
        &mut self.events
    }

    pub fn command_sender(&self) -> &Sender<CommandRequest> {
        &self.commands
    }

    pub fn query_sender(&self) -> &Sender<QueryEnvelope> {
        &self.queries
    }

    pub fn into_parts(
        self,
    ) -> (Sender<CommandRequest>, Sender<QueryEnvelope>, EventReceiver<GlobalEvent>) {
        (self.commands, self.queries, self.events)
    }
}
