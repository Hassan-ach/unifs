#![allow(dead_code)]

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use async_broadcast::{broadcast, Sender as EventSender};
use async_channel::{bounded, Receiver};
use protocol::{
    Command, CommandRequest, CoreHandle, ErrorDto, GlobalEvent, ProtocolError, Query,
    QueryEnvelope, QueryReply, RequestEvent, RequestEventSender,
};
use types::{RequestId, Timestamp};

use crate::error::Error;
use crate::ports::{Clock, FileDialogs, FileMetadata, IdentifierSource};

pub struct FakeCore {
    handle: Option<CoreHandle>,
    events: EventSender<GlobalEvent>,
    command_receiver: Receiver<CommandRequest>,
    query_receiver: Receiver<QueryEnvelope>,
    commands: Arc<Mutex<Vec<(RequestId, Command)>>>,
    queries: Arc<Mutex<Vec<Query>>>,
    command_scripts: Arc<Mutex<VecDeque<CommandScript>>>,
    query_scripts: Arc<Mutex<VecDeque<QueryReply>>>,
    held_terminals: Arc<Mutex<VecDeque<(RequestEventSender, RequestEvent)>>>,
}

struct CommandScript {
    events: Vec<RequestEvent>,
    hold_terminal: bool,
}

impl FakeCore {
    pub fn new() -> Self {
        let (command_sender, command_receiver) = bounded(64);
        let (query_sender, query_receiver) = bounded(64);
        let (events, event_receiver) = broadcast(64);
        let handle = CoreHandle::new(command_sender, query_sender, event_receiver);
        Self {
            handle: Some(handle),
            events,
            command_receiver,
            query_receiver,
            commands: Arc::new(Mutex::new(Vec::new())),
            queries: Arc::new(Mutex::new(Vec::new())),
            command_scripts: Arc::new(Mutex::new(VecDeque::new())),
            query_scripts: Arc::new(Mutex::new(VecDeque::new())),
            held_terminals: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    pub fn handle(&self) -> CoreHandle {
        self.handle.as_ref().expect("fake core handle").clone()
    }

    pub fn script_command(&self, events: Vec<RequestEvent>) {
        self.command_scripts
            .lock()
            .expect("scripts")
            .push_back(CommandScript { events, hold_terminal: false });
    }

    pub fn script_command_partial(&self, events: Vec<RequestEvent>) {
        self.command_scripts
            .lock()
            .expect("scripts")
            .push_back(CommandScript { events, hold_terminal: true });
    }

    pub fn release_terminal(&self) {
        let held = self.held_terminals.lock().expect("held").pop_front();
        if let Some((sender, event)) = held {
            let _ = sender.send(event);
        }
    }

    pub fn held_terminals(&self) -> usize {
        self.held_terminals.lock().expect("held").len()
    }

    pub fn script_query(&self, reply: QueryReply) {
        self.query_scripts.lock().expect("scripts").push_back(reply);
    }

    pub fn pump(&self) {
        while let Ok(request) = self.command_receiver.try_recv() {
            let (envelope, event_sender) = request.into_parts();
            let (request_id, command) = envelope.into_parts();
            self.commands.lock().expect("commands").push((request_id, command));
            let script = self.command_scripts.lock().expect("scripts").pop_front();
            match script {
                Some(script) => {
                    let mut script_events = script.events;
                    if script.hold_terminal
                        && script_events.last().is_some_and(RequestEvent::is_terminal)
                    {
                        if let Some(terminal) = script_events.pop() {
                            for event in script_events {
                                let _ = event_sender.send(event);
                            }
                            self.held_terminals
                                .lock()
                                .expect("held")
                                .push_back((event_sender.clone(), terminal));
                        }
                    } else {
                        for event in script_events {
                            let _ = event_sender.send(event);
                        }
                    }
                }
                None => {
                    let error = ErrorDto::from_protocol_error(ProtocolError::CommandBusClosed);
                    let _ = event_sender.send(RequestEvent::Failed(error));
                }
            }
        }
        while let Ok(envelope) = self.query_receiver.try_recv() {
            let (query, reply) = envelope.into_parts();
            self.queries.lock().expect("queries").push(query);
            let script = self.query_scripts.lock().expect("scripts").pop_front();
            match script {
                Some(QueryReply::Ok(result)) => {
                    let _ = reply.reply(result);
                }
                Some(QueryReply::Failed(error)) => {
                    let _ = reply.fail(error);
                }
                None => {
                    let error = ErrorDto::from_protocol_error(ProtocolError::QueryBusClosed);
                    let _ = reply.fail(error);
                }
            }
        }
    }

    pub fn commands(&self) -> Vec<(RequestId, Command)> {
        self.commands.lock().expect("commands").clone()
    }

    pub fn queries(&self) -> Vec<Query> {
        self.queries.lock().expect("queries").clone()
    }

    pub fn send_event(&self, event: GlobalEvent) {
        let _ = self.events.try_broadcast(event);
    }

    pub fn overflow_events(&mut self, count: usize) {
        self.events.set_overflow(true);
        for _ in 0..count {
            let _ = self.events.try_broadcast(GlobalEvent::RecoveryStatusChanged(
                protocol::RecoveryStatusChanged { copies_present: 1, copies_total: 5 },
            ));
        }
    }

    pub fn close_events(&self) {
        self.events.close();
    }
}

impl Default for FakeCore {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for FakeCore {
    fn drop(&mut self) {
        drop(self.handle.take());
    }
}

pub struct FakeIdentifiers {
    ids: Mutex<VecDeque<RequestId>>,
    next: Mutex<u64>,
    sequence: bool,
}

impl FakeIdentifiers {
    pub fn with(ids: Vec<RequestId>) -> Self {
        Self { ids: Mutex::new(ids.into()), next: Mutex::new(1), sequence: false }
    }

    pub fn sequence() -> Self {
        Self { ids: Mutex::new(VecDeque::new()), next: Mutex::new(1), sequence: true }
    }

    pub fn exhausted() -> Self {
        Self::with(Vec::new())
    }

    pub fn push(&self, id: RequestId) {
        self.ids.lock().expect("identifiers").push_back(id);
    }
}

impl IdentifierSource for FakeIdentifiers {
    fn next_request_id(&self) -> Result<RequestId, Error> {
        if let Some(id) = self.ids.lock().expect("identifiers").pop_front() {
            return Ok(id);
        }
        if !self.sequence {
            return Err(Error::IdentifiersExhausted);
        }
        let mut next = self.next.lock().expect("identifier counter");
        let value = *next;
        *next = next.saturating_add(1);
        let text = format!("00000000-0000-4000-8000-{value:012}");
        RequestId::parse_str(&text).map_err(|_| Error::IdentifiersExhausted)
    }
}

pub struct FakeMetadata {
    sizes: Mutex<Vec<(PathBuf, Option<u64>)>>,
}

impl FakeMetadata {
    pub fn new() -> Self {
        Self { sizes: Mutex::new(Vec::new()) }
    }

    pub fn set(&self, path: impl Into<PathBuf>, size: Option<u64>) {
        self.sizes.lock().expect("sizes").push((path.into(), size));
    }
}

impl FileMetadata for FakeMetadata {
    fn size(&self, path: &Path) -> Option<u64> {
        self.sizes
            .lock()
            .expect("sizes")
            .iter()
            .find(|(candidate, _)| candidate == path)
            .and_then(|(_, size)| *size)
    }
}

pub struct FakeDialogs {
    files: Mutex<Option<Vec<PathBuf>>>,
    save: Mutex<Option<PathBuf>>,
    suggested: Mutex<Vec<String>>,
    fail_next: AtomicBool,
}

impl FakeDialogs {
    pub fn new() -> Self {
        Self {
            files: Mutex::new(None),
            save: Mutex::new(None),
            suggested: Mutex::new(Vec::new()),
            fail_next: AtomicBool::new(false),
        }
    }

    pub fn set_pick_files(&self, files: Option<Vec<PathBuf>>) {
        *self.files.lock().expect("files") = files;
    }

    pub fn set_pick_save(&self, path: Option<PathBuf>) {
        *self.save.lock().expect("save") = path;
    }

    pub fn fail_next(&self) {
        self.fail_next.store(true, Ordering::SeqCst);
    }

    pub fn suggested_names(&self) -> Vec<String> {
        self.suggested.lock().expect("suggested").clone()
    }

    pub fn take_pick_files(&self) -> Result<Option<Vec<PathBuf>>, Error> {
        self.take_failure()?;
        Ok(self.files.lock().expect("files").clone())
    }

    pub fn take_pick_save(&self, suggested_name: &str) -> Result<Option<PathBuf>, Error> {
        self.take_failure()?;
        self.suggested.lock().expect("suggested").push(suggested_name.to_owned());
        Ok(self.save.lock().expect("save").clone())
    }

    fn take_failure(&self) -> Result<(), Error> {
        if self.fail_next.swap(false, Ordering::SeqCst) {
            return Err(Error::DialogsFailed);
        }
        Ok(())
    }
}

impl Default for FakeDialogs {
    fn default() -> Self {
        Self::new()
    }
}

impl FileDialogs for FakeDialogs {
    fn pick_files(&self, _cx: &gpui_kit::App) -> crate::ports::DialogFuture<Vec<PathBuf>> {
        let result = self.take_pick_files();
        Box::pin(async move { result })
    }

    fn pick_save_path(
        &self,
        _cx: &gpui_kit::App,
        suggested_name: &str,
    ) -> crate::ports::DialogFuture<PathBuf> {
        let result = self.take_pick_save(suggested_name);
        Box::pin(async move { result })
    }
}

pub struct FakeClock {
    now_ms: Mutex<i64>,
    fail_next: AtomicBool,
}

impl FakeClock {
    pub fn new(now_ms: i64) -> Self {
        Self { now_ms: Mutex::new(now_ms), fail_next: AtomicBool::new(false) }
    }

    pub fn set(&self, now_ms: i64) {
        *self.now_ms.lock().expect("clock") = now_ms;
    }

    pub fn advance(&self, delta_ms: i64) {
        let mut now = self.now_ms.lock().expect("clock");
        *now = now.saturating_add(delta_ms);
    }

    pub fn fail_next(&self) {
        self.fail_next.store(true, Ordering::SeqCst);
    }
}

impl Default for FakeClock {
    fn default() -> Self {
        Self::new(0)
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Result<Timestamp, Error> {
        if self.fail_next.swap(false, Ordering::SeqCst) {
            return Err(Error::ClockFailed);
        }
        Ok(Timestamp { unix_ms: *self.now_ms.lock().expect("clock") })
    }
}
