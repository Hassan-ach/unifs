#![allow(dead_code)]

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use async_broadcast::{broadcast, Sender as EventSender};
use async_channel::bounded;
use unifs_protocol::{
    Command, CoreHandle, ErrorDto, GlobalEvent, ProtocolError, Query, QueryReply, RequestEvent,
};
use unifs_types::{RequestId, Timestamp};

use crate::error::Error;
use crate::ports::{Clock, FileDialogs, IdentifierSource};

pub struct FakeCore {
    handle: Option<CoreHandle>,
    events: EventSender<GlobalEvent>,
    commands: Arc<Mutex<Vec<(RequestId, Command)>>>,
    queries: Arc<Mutex<Vec<Query>>>,
    command_scripts: Arc<Mutex<VecDeque<Vec<RequestEvent>>>>,
    query_scripts: Arc<Mutex<VecDeque<QueryReply>>>,
    command_thread: Option<JoinHandle<()>>,
    query_thread: Option<JoinHandle<()>>,
}

impl FakeCore {
    pub fn new() -> Self {
        let (command_sender, command_receiver) = bounded(64);
        let (query_sender, query_receiver) = bounded(64);
        let (events, event_receiver) = broadcast(64);
        let handle = CoreHandle::new(command_sender, query_sender, event_receiver);
        let commands = Arc::new(Mutex::new(Vec::new()));
        let queries = Arc::new(Mutex::new(Vec::new()));
        let command_scripts = Arc::new(Mutex::new(VecDeque::new()));
        let query_scripts = Arc::new(Mutex::new(VecDeque::new()));

        let command_thread = {
            let commands = Arc::clone(&commands);
            let scripts = Arc::clone(&command_scripts);
            std::thread::spawn(move || {
                while let Ok(request) = command_receiver.recv_blocking() {
                    let (envelope, events) = request.into_parts();
                    let (request_id, command) = envelope.into_parts();
                    commands.lock().expect("commands").push((request_id, command));
                    let script = scripts.lock().expect("scripts").pop_front();
                    match script {
                        Some(script) => {
                            for event in script {
                                let _ = events.send(event);
                            }
                        }
                        None => {
                            let error =
                                ErrorDto::from_protocol_error(ProtocolError::CommandBusClosed);
                            let _ = events.send(RequestEvent::Failed(error));
                        }
                    }
                }
            })
        };
        let query_thread = {
            let queries = Arc::clone(&queries);
            let scripts = Arc::clone(&query_scripts);
            std::thread::spawn(move || {
                while let Ok(envelope) = query_receiver.recv_blocking() {
                    let (query, reply) = envelope.into_parts();
                    queries.lock().expect("queries").push(query);
                    let script = scripts.lock().expect("scripts").pop_front();
                    match script {
                        Some(QueryReply::Ok(result)) => {
                            let _ = reply.reply(result);
                        }
                        Some(QueryReply::Failed(error)) => {
                            let _ = reply.fail(error);
                        }
                        None => {
                            let error =
                                ErrorDto::from_protocol_error(ProtocolError::QueryBusClosed);
                            let _ = reply.fail(error);
                        }
                    }
                }
            })
        };

        Self {
            handle: Some(handle),
            events,
            commands,
            queries,
            command_scripts,
            query_scripts,
            command_thread: Some(command_thread),
            query_thread: Some(query_thread),
        }
    }

    pub fn handle(&self) -> CoreHandle {
        self.handle.as_ref().expect("fake core handle").clone()
    }

    pub fn script_command(&self, events: Vec<RequestEvent>) {
        self.command_scripts.lock().expect("scripts").push_back(events);
    }

    pub fn script_query(&self, reply: QueryReply) {
        self.query_scripts.lock().expect("scripts").push_back(reply);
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
}

impl Default for FakeCore {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for FakeCore {
    fn drop(&mut self) {
        drop(self.handle.take());
        if let Some(thread) = self.command_thread.take() {
            let _ = thread.join();
        }
        if let Some(thread) = self.query_thread.take() {
            let _ = thread.join();
        }
    }
}

pub struct FakeIdentifiers {
    ids: Mutex<VecDeque<RequestId>>,
}

impl FakeIdentifiers {
    pub fn with(ids: Vec<RequestId>) -> Self {
        Self { ids: Mutex::new(ids.into()) }
    }

    pub fn push(&self, id: RequestId) {
        self.ids.lock().expect("identifiers").push_back(id);
    }
}

impl IdentifierSource for FakeIdentifiers {
    fn next_request_id(&self) -> Result<RequestId, Error> {
        self.ids.lock().expect("identifiers").pop_front().ok_or(Error::IdentifiersExhausted)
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
    fn pick_files(&self) -> Result<Option<Vec<PathBuf>>, Error> {
        self.take_failure()?;
        Ok(self.files.lock().expect("files").clone())
    }

    fn pick_save_path(&self, suggested_name: &str) -> Result<Option<PathBuf>, Error> {
        self.take_failure()?;
        self.suggested.lock().expect("suggested").push(suggested_name.to_owned());
        Ok(self.save.lock().expect("save").clone())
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
