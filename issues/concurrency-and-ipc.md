# Concurrency and IPC

Prefix `IPC`. Lock scope, async runtime, protocol, transport and database concurrency.

---

### IPC-05 · MEDIUM · open · E2
**Browser bridge starves inbound messages while idle**

- **Where:** `crates/ipc/src/browser_client.rs:119-164`
- **Evidence:** the outer loop selects only on `command_rx`/`query_rx`; inbound WebSocket frames are read only inside a branch entered due to outbound activity. When the UI is idle, `GlobalEvent`s and late replies sit unprocessed in `in_rx` until the user issues another command. The native bridge handles this correctly by selecting on inbound too (`crates/ipc/src/client.rs:116-167`).
- **Fix:** add `inbound = in_rx.recv()` as a third branch of the outer select (or one `select!` over all four futures).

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
