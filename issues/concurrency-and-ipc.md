# Concurrency and IPC

Prefix `IPC`. Lock scope, async runtime, protocol, transport and database concurrency.

---

### IPC-05 · MEDIUM · open · E2
**Browser bridge starves inbound messages while idle**

- **Where:** `crates/ipc/src/browser_client.rs:119-164`
- **Evidence:** the outer loop selects only on `command_rx`/`query_rx`; inbound WebSocket frames are read only inside a branch entered due to outbound activity. When the UI is idle, `GlobalEvent`s and late replies sit unprocessed in `in_rx` until the user issues another command. The native bridge handles this correctly by selecting on inbound too (`crates/ipc/src/client.rs:116-167`).
- **Fix:** add `inbound = in_rx.recv()` as a third branch of the outer select (or one `select!` over all four futures).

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

### IPC-10 · MEDIUM · open · E2
**Blocking filesystem I/O and CPU-heavy media decode on the async runtime**

- **Where:** `crates/app/src/ports.rs:82-127` (`SystemFiles` uses `std::fs`), called from `crates/app/src/files/upload.rs:73-108`, `crates/app/src/files/download.rs:91`, `crates/app/src/commit.rs:60-69`; `crates/app/src/files/local_io.rs:21-70`; `crates/storage/src/download/mod.rs:268`
- **Evidence:** synchronous file reads/writes of arbitrarily large files, thumbnail rendering and video decode run on tokio worker threads, often while the state lock is held (IPC-01), stalling other tasks.
- **Fix:** move media probing/thumbnail rendering to `spawn_blocking`, and use `tokio::fs` or a dedicated I/O thread for file handles.
- **Confirmed by:** two independent reviewers (performance, daemon/desktop quality).

---

### IPC-12 · LOW · open · E2
**Client pending maps are cleared only by replies, so UI timeouts leak senders**

- **Where:** `crates/ipc/src/client.rs:34-43,184,202`
- **Evidence:** query/command senders are inserted on submit and removed only on reply, terminal event or connection close. The UI abandons handles on timeout (`crates/ui-nsh/src/services/protocol_ui/ipc.rs:9,19-21,26-38`) but the bridge-side entry stays; repeated timeouts accumulate senders and their channels.
- **Fix:** remove the entry on timeout/cancel via a cancellation handle keyed by correlation id.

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

---

### IPC-19 · LOW · open · E1
**Oversized frames are closed without the protocol error message**

- **Where:** `crates/ipc/src/connection/mod.rs:11-17`, `crates/ipc/src/connection/client.rs:116-128`
- **Evidence:** the WebSocket layer is configured with `max_message_size = 1 MiB`, so it rejects a larger frame before the app-level check at `:116` can run. Sending a 1.1 MB text frame closes the connection with no `CoreToUi::Error`, while a malformed JSON frame of allowed size gets `Error(invalid message format)` first. The app-level branch is unreachable.
- **Fix:** lower the app-level threshold or handle the tungstenite capacity error to send an error before closing.

---

### KNOWN-07 · LOW · known · E2
**`ConnectionGuard::drop` spins up to 50 times under lock contention**

- **Where:** `crates/ipc/src/connection/guard.rs:11-33` (the retry loop)
- **Evidence:** `Drop` retries `try_lock()` up to 50 times with `std::thread::yield_now()` between attempts; under contention this delays task cleanup and keeps connection slots occupied longer.
- **Fix:** replace the spin with a bounded blocking lock, or restructure so `Drop` does not need the lock.
- **Still present:** yes.
