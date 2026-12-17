# Concurrency and IPC

Prefix `IPC`. Lock scope, async runtime, protocol, transport and database concurrency.

---

### IPC-01 · HIGH · partial · E2
**Global `CoreState` lock is held across entire command execution and sync polls**

- **Where:** `crates/app/src/state/mod.rs`, `crates/app/src/commands.rs`, `crates/app/src/files/upload.rs`, `crates/app/src/files/download.rs`, `crates/app/src/sync_task.rs`, `crates/app/src/dispatch.rs`
- **Evidence:** command execution used to take `state.lock().await` once and await the whole command inside it, so a multi-GB upload/download held the single tokio `Mutex` for minutes and stalled sync, session-state reads, recovery/rotation entry points and all other commands. The sync task took the same lock for its entire poll, and queries without a `QueryContext` needed it too.
- **Fix applied (pieces):** `db::Database` is its own lockable piece: it owns an `Arc<Mutex<Connection>>`, derives `Clone` and is `Send + Sync`, so every call site is unchanged and a holder of one handle can work while the `CoreState` lock is held elsewhere (`crates/db/src/database/mod.rs`; proven by `cloned_handles_share_one_connection_across_threads`). `AppRng` is likewise a shared handle with its own internal lock. `CoreState` keeps one lock for the state that is transactionally coupled: vault session, keys, vault ids, accounts, pending/deferred accounts, applied log and sync pause. That group stays together because flows such as vault creation (pending accounts become vault accounts), rotation and master move mutate both sides in one transaction. A grouped `AppState` wrapper that also owned the same handles was implemented and then removed: it duplicated the handles instead of splitting the state, so the pieces live in `CoreState` alone (`crates/app/src/state/mod.rs`).
- **Fix applied (transfers):** `commands::execute` locks per command instead of once. `UploadFiles` and `DownloadFile` run as three phases: prepare (short lock), transfer (`run_upload`/`run_download` with no lock), finish (short lock). The unlocked phase receives a `TransferContext` built under the prepare lock (database, rng, clock and config clones) instead of `&mut CoreState`, so its type signature cannot reach the rest of the state (`crates/app/src/files/upload.rs`, `crates/app/src/files/download.rs`).
- **Fix applied (connect):** `ConnectAccount` runs the browser authorization without the lock: `connect_guard` validates and captures the factory, browser and clock, `authorize` waits unlocked, and `connect_finish` re-validates and applies the result under the lock (`crates/app/src/accounts/connect.rs`, `crates/app/src/commands.rs`).
- **Fix applied (sync path):** the sync poll is three phases too: `prepare` (short lock snapshot), `plan` (remote listings, downloads and record decoding with no lock), and `apply` (short lock). `sync_task` drops the guard between phases (`crates/app/src/sync_flow.rs`, `crates/app/src/sync_task.rs`).
- **Fix applied (maintenance):** `after_commit` now only marks backup and compaction as due; the maintenance pass after a command (also after sync polls and startup recovery) drains them in prepare/run/apply phases, with the mirror and compaction provider work running unlocked (`crates/app/src/maintenance.rs`, `crates/app/src/backup.rs`, `crates/app/src/compaction.rs`).
- **Fix applied (rebuild):** the rebuild downloads no longer hold the lock. Unlock and recovery-unlock run `unlock_start` (discover, begin the rebind under the lock), `unlock_download` (snapshot discovery, record downloads, decode and replay with no lock) and `unlock_finish` (rebinds, key save, DB rebuild, session publish under the lock). The sync rebuild pre-downloads in the unlocked plan phase and only applies when the vault id, envelope revision and session revision are unchanged, so a concurrent command discards the stale rebuild instead of being overwritten. `state.rebuild_in_progress` makes the sync task stand down during an unlock rebuild (`crates/app/src/vault_flow.rs`, `vault_rebuild.rs`, `sync_flow.rs`).
- **Remaining:** vault lifecycle commands still hold the lock for their provider I/O: envelope discovery in `unlock_start`, recovery preparation, vault create, password change, key rotation, and master move/migration.
- **Review findings accepted:** a compaction pass prepared before a remote key rotation can waste space by re-uploading a stale old-key snapshot (it is never selected); the query context keeps an outer `Mutex` around the shared `Database` for its poisoned-lock contract; a poisoned database mutex fails closed until restart; `DbStoragePorts::save` is no longer one atomic journal read-modify-write. CLI/UI command waits have no deadline by design (a transfer may take arbitrarily long), while query waits keep a timeout.
- **Confirmed by:** two independent reviewers (performance, daemon/desktop quality).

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
