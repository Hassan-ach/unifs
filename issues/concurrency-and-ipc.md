# Concurrency and IPC

Prefix `IPC`. Lock scope, async runtime, protocol, transport and database concurrency.

---

### IPC-01 · HIGH · partial · E2
**Global `CoreState` lock is held across entire command execution and sync polls**

- **Where:** `crates/app/src/dispatch.rs:251-254`, `crates/app/src/sync_task.rs:39-75`, `crates/app/src/dispatch.rs:57` (single command-worker thread), `crates/app/src/files/upload.rs:181`, `crates/app/src/files/download.rs:105`
- **Evidence:** `execute()` takes `state.lock().await` and then awaits `commands::execute(&mut guard, …)` to completion. Every upload/download runs inside that guard, so a multi-GB transfer holds the single tokio `Mutex` for minutes. The sync task takes the same lock for its entire poll (`load_store`, listings, record downloads), and queries without a `QueryContext` need it too. One long transfer therefore stalls sync, session-state reads, recovery/rotation entry points and all other commands.
- **Verify:** integration test that starts a slow upload (dev provider with delay) and issues a `Status`/listing query; assert the query returns in well under a second. Today it waits for the upload.
- **Fix:** shard `CoreState` (session state, accounts/locations, DB are separable), or take what a command needs, drop the guard for provider I/O, and re-acquire to commit.
- **Fix applied (sync path):** the sync poll is now three phases: `prepare` (short lock snapshot), `plan` (remote listings, downloads and record decoding with no lock at all), and `apply` (short lock to apply records). `sync_task` drops the guard between phases (`crates/app/src/sync_flow.rs`, `crates/app/src/sync_task.rs`). This is enforced by the type signatures: `plan` cannot touch `CoreState`. `cargo test -p app --lib` passes (65 tests).
- **Remaining:** command execution still holds the lock for the whole command (`crates/app/src/dispatch.rs:251-254`). Removing that requires splitting `CoreState`, which is the multi-day refactor described above.
- **Confirmed by:** two independent reviewers (performance, daemon/desktop quality).

---

### IPC-02 · HIGH · open · E2
**CLI upload/download time out after 30 s while the daemon keeps working**

- **Where:** `crates/ui-cli/src/commands/upload_files.rs:29`, `crates/ui-cli/src/commands/download_file.rs:16` (`DEFAULT_COMMAND_TIMEOUT` is 60 s and has the same problem)
- **Evidence:** `wait_for_command_terminal(&handle, Duration::from_secs(30))` is used for real file transfers. Any non-trivial transfer exceeds it; the CLI prints a timeout error and exits 1 while the daemon completes the operation (the daemon ignores client disappearance: `events.send(...)` failures are discarded at `crates/app/src/files/upload.rs:68` and `crates/app/src/dispatch.rs:139-156`).
- **Verify:** run a transfer that takes longer than 30 s against the dev provider with a delay; observe CLI failure and daemon completion.
- **Fix:** no timeout (or a very large one) for transfer commands, or a cancellable wait (`CancelOperation`) that reports "still running" instead of failure.

---

### IPC-03 · HIGH · open · E2
**Desktop UI: 120 s deadline plus 10 ms busy-poll on a single serialized IPC connection**

- **Where:** `crates/ui-nsh/src/services/protocol_ui/ipc.rs:8-39`, `crates/ipc/src/connection/client.rs:270-301`
- **Evidence:** `await_terminal_command`/`await_query_reply` poll `try_next_event`/`try_receive` every 10 ms and give up after 120 s. The UI shares one `DaemonClient` connection, and the server handles one inbound message at a time per connection (it awaits the command's terminal event inside `dispatch`). While an upload runs, every query (folder listing, session state, operations) is queued behind it and usually hits the 120 s deadline; uploads longer than 2 minutes also fail in the UI even though they continue in the daemon.
- **Verify:** manual or UI test: start an upload longer than 2 minutes, request a folder listing, observe "Timed out waiting for the daemon to finish this action."
- **Fix:** await the async receivers (`event_receiver().recv().await`, `reply_receiver().recv().await`) with `tokio::time::timeout`; separate long-running command traffic from query traffic (second connection or concurrent server dispatch); make the timeout per command kind or cancellable.
- **Confirmed by:** two independent reviewers (daemon/desktop quality, performance).

---

### IPC-04 · MEDIUM · fixed · E2
**Per-connection event poller exits permanently when the event channel is full**

- **Where:** `crates/ipc/src/connection/client.rs:41-56`
- **Evidence:** `try_send` on the bounded(256) channel treats `Full` exactly like `Closed` and returns. While the connection task is busy with a long command, events pile up; after 256 the poller dies and that connection never receives another global event (including `VaultLocked`) until reconnect. The log message ("event channel closed") is wrong for `Full`.
- **Fix:** match on `TrySendError::{Full, Closed}`; on `Full` use `send().await` (backpressure) or drop the event and continue.
- **Fix applied:** the poller now awaits `send()` (natural backpressure, exits only when the receiver is gone), and `serve_connection` aborts the poller when the connection ends. `cargo test -p ipc` passes.
- **Confirmed by:** two independent reviewers (core quality, memory).

---

### IPC-05 · MEDIUM · open · E2
**Browser bridge starves inbound messages while idle**

- **Where:** `crates/ipc/src/browser_client.rs:119-164`
- **Evidence:** the outer loop selects only on `command_rx`/`query_rx`; inbound WebSocket frames are read only inside a branch entered due to outbound activity. When the UI is idle, `GlobalEvent`s and late replies sit unprocessed in `in_rx` until the user issues another command. The native bridge handles this correctly by selecting on inbound too (`crates/ipc/src/client.rs:116-167`).
- **Fix:** add `inbound = in_rx.recv()` as a third branch of the outer select (or one `select!` over all four futures).

---

### IPC-06 · MEDIUM · open · E2
**IPC server buffers a command's entire event stream until the terminal event**

- **Where:** `crates/ipc/src/connection/client.rs:270-301` (`collect_request_events`), called from `dispatch` at `:225-228`, sent by `run` at `:111-123`; unbounded per-request channel at `crates/protocol/src/bus.rs:193`
- **Evidence:** the loop pushes every `CoreToUi::RequestEvent` into `outbound: Vec` and returns only at the terminal event; `run` writes the responses afterwards. Progress is coalesced to 10/s, so an hour-long transfer retains ~36k entries and delivers no incremental output (the UI only sees live progress via the separate `GlobalEvent` path). This contradicts the streaming model described in `docs/src/concepts/ui-bus.md`.
- **Fix:** forward each event to the WebSocket as it arrives, keeping only the terminal bookkeeping; bound the channel with an explicit overflow policy.
- **Confirmed by:** three independent reviewers (core quality, memory, undocumented-bug hunt).

---

### IPC-07 · MEDIUM · open · E2
**Daemon keeps running with no IPC endpoint when a server task dies**

- **Where:** `crates/daemon/src/main.rs:56-58,66-68`, `crates/ipc/src/server.rs:63`, `crates/ipc/src/tcp_server.rs:48`
- **Evidence:** `let _ = server.run().await;` discards `IpcdError`. `accept().await?` treats every accept error (`EMFILE`, `ECONNABORTED`, `EINTR`, listener failure) as fatal. The daemon then waits only for SIGINT/SIGTERM, so it keeps running and looks healthy while every client gets connection refused, with no log and no exit.
- **Fix:** retry transient accept errors; observe the task result and either restart the listener with backoff or shut the daemon down; at minimum log at error level.
- **Confirmed by:** three independent reviewers (daemon/desktop quality, core quality, undocumented-bug hunt).

---

### IPC-08 · MEDIUM · open · E2
**Two SQLite connections to the same file with no `busy_timeout`, so a successful command can be reported as failed**

- **Where:** `crates/app/src/builder/mod.rs:212,221-228`, `crates/db/src/database/lifecycle.rs:37-41`, `crates/app/src/ops.rs:176-186`
- **Evidence:** the daemon opens the DB twice (state connection and `shared_db` for `OperationRegistry` + `QueryContext`). Only `foreign_keys` and WAL are set (verified: `rg 'busy_timeout|synchronous' crates/db/src` returns no matches). A concurrent writer gets `SQLITE_BUSY` immediately; `OperationRegistry::finish` turns a failed `record_command_completion` into `RequestEvent::Failed`, i.e. a command that executed successfully is reported as failed to the client.
- **Verify:** integration test holding a write transaction on one connection and writing on the other; expect an immediate busy error.
- **Fix:** set `PRAGMA busy_timeout` (e.g. 5 s) on both connections, plus `synchronous=NORMAL` for WAL, or funnel all writes through one connection.
- **Confirmed by:** three independent reviewers (performance, daemon/desktop quality, memory).

---

### IPC-09 · MEDIUM · open · E2
**Socket bind unlinks a live listener, and no single-instance lock exists**

- **Where:** `crates/ipc/src/socket.rs:10-22`, `crates/daemon/src/main.rs` (bind and shutdown)
- **Evidence:** `bind_listener` removes any existing socket path unconditionally, and the daemon removes the socket on shutdown. Two daemon instances can therefore unlink each other's live socket (the second steals the path; the first's exit deletes the second's), while both processes keep running against the same SQLite data dir and cloud vault (double sync, double uploads, keyring races).
- **Verify:** start two daemons and observe the second unlinking the first's socket.
- **Fix:** attempt a connect first and refuse to start if a daemon answers; take an advisory lock (`flock`) on a lock file in the data dir; only unlink a socket you own.
- **Confirmed by:** two independent reviewers (core quality, daemon/desktop quality).

---

### IPC-10 · MEDIUM · open · E2
**Blocking filesystem I/O and CPU-heavy media decode on the async runtime**

- **Where:** `crates/app/src/ports.rs:82-127` (`SystemFiles` uses `std::fs`), called from `crates/app/src/files/upload.rs:73-108`, `crates/app/src/files/download.rs:91`, `crates/app/src/commit.rs:60-69`; `crates/app/src/files/local_io.rs:21-70`; `crates/storage/src/download/mod.rs:268`
- **Evidence:** synchronous file reads/writes of arbitrarily large files, thumbnail rendering and video decode run on tokio worker threads, often while the state lock is held (IPC-01), stalling other tasks.
- **Fix:** move media probing/thumbnail rendering to `spawn_blocking`, and use `tokio::fs` or a dedicated I/O thread for file handles.
- **Confirmed by:** two independent reviewers (performance, daemon/desktop quality).

---

### IPC-11 · MEDIUM · open · E2
**Wire protocol version is written but never validated**

- **Where:** `crates/protocol/src/wire.rs:9-21`, `crates/ipc/src/framing.rs`
- **Evidence:** `WireEnvelope.version` is a plain `u32`; neither client nor server compares it with `WIRE_VERSION`. A mismatched peer is accepted and then fails with confusing serde errors or silently misinterprets enum variants.
- **Fix:** validate `version == WIRE_VERSION` on receipt and reply with an explicit version error.

---

### IPC-12 · LOW · open · E2
**Client pending maps are cleared only by replies, so UI timeouts leak senders**

- **Where:** `crates/ipc/src/client.rs:34-43,184,202`
- **Evidence:** query/command senders are inserted on submit and removed only on reply, terminal event or connection close. The UI abandons handles on timeout (`crates/ui-nsh/src/services/protocol_ui/ipc.rs:9,19-21,26-38`) but the bridge-side entry stays; repeated timeouts accumulate senders and their channels.
- **Fix:** remove the entry on timeout/cancel via a cancellation handle keyed by correlation id.

---

### IPC-13 · LOW · open · E2
**Detached event-poller task per connection**

- **Where:** `crates/ipc/src/connection/client.rs:41-59,308-317`
- **Evidence:** `serve_connection` discards the poller `JoinHandle`. After a client disconnects the poller stays blocked in `event_receiver.next()` until the next global event arrives (then `try_send` fails and it exits). With no events it lives forever, holding command/query senders so `dispatch` never observes channel closure.
- **Fix:** keep the handle and abort it when the connection future completes, or select on a shutdown token.

---

### IPC-14 · LOW · open · E2
**Tracing span guard held across `.await`**

- **Where:** `crates/app/src/dispatch.rs:188-189,214-224`
- **Evidence:** `let _guard = span.enter();` in an async fn that then awaits; when the future migrates between worker threads, events can be attributed to the wrong task.
- **Fix:** use `tracing::Instrument` / `.instrument(span)` on the future.

---

### IPC-15 · LOW · open · E2
**Operation registry mutex is held during database writes**

- **Where:** `crates/app/src/ops.rs:155-202`
- **Evidence:** `finish` holds the `std::sync::Mutex<Inner>` while `record_completion` locks the DB and performs an fsync'd insert. Every `operations()`, `running_mutations()` and `cancel()` call blocks during that write.
- **Fix:** compute the canonical event under the lock, release it, persist, then re-lock to store the terminal event (or serialize persistence through a queue).
- **Cross-ref:** MEM-11.
