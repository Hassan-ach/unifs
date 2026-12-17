# Security

Prefix `SEC`. 6 entries: 1 critical, 1 high, 3 medium, 1 low.

---

### SEC-01 · CRITICAL · fixed · E2
**Secrets are silently replaced by the literal `"[secret]"` on the IPC wire**

- **Where:** `crates/protocol/src/secret.rs:47-54` (serializer), `crates/ipc/src/client.rs:186`, `crates/ipc/src/browser_client.rs:190` (serialize), `crates/ipc/src/connection/client.rs:94-111` (deserialize + dispatch), `crates/app/src/commands.rs:33-35` (consumption)
- **Evidence:** `SecretString` always serializes as `"[secret]"`, and the UI talks to the daemon only through serde-encoded WebSocket frames. Every secret-bearing command (`CreateVault`, `UnlockVault`, `UnlockWithRecoveryKey`, `ChangePassword`, `RegenerateRecoveryKeys`, `RotateVaultKey`) reaches the daemon with the placeholder; the daemon then runs e.g. `vault_flow::unlock(state, b"[secret]")`. The protocol test `crates/protocol/tests/secret_string.rs:70` asserts `restored.expose_secret() == "[secret]"`. `docs/src/crates/protocol.md:222` says the live bus passes values by move and warns not to add a byte-level hop for secret-bearing messages, but `crates/ui-nsh/src/services/daemon.rs:92-105` and `crates/ui-cli/src/commands/mod.rs:82-92` do exactly that byte-level hop. `Command::contains_secret` (`crates/protocol/src/command.rs:59-61`) exists but is only used in protocol tests (`crates/protocol/tests/command_messages.rs:144,182`).
- **Impact:** a vault created through the daemon or CLI is effectively sealed with a publicly known placeholder password; a vault created in-process can never be unlocked through the daemon.
- **Verify:** round-trip `Command::UnlockVault` through the WebSocket envelope and assert the daemon receives the real password. Today it receives `"[secret]"` (covered indirectly by the existing test at `crates/protocol/tests/secret_string.rs:70`).
- **Fix:** either reject `contains_secret()` commands at the IPC boundary with an explicit error and route password entry to the daemon side (TTY/agent prompt), or carry the secret in a dedicated wire type that serializes the value but is excluded from logs and `Debug`. Silent substitution is the worst of the three options.
- **Fix applied:** `SecretString` now serializes its value (`crates/protocol/src/secret.rs:47-54`); `Debug`/`Display` still redact. The protocol tests were inverted to assert the value survives the wire while formatting never shows it, and the docs gotchas were rewritten. Verified by `secret_value_survives_serialization_for_the_ipc_wire` (failed before the fix with `left: "[secret]"`).

---

### SEC-02 · HIGH · open · E2
**TCP WebSocket endpoint is unauthenticated and has no Origin check**

- **Where:** `crates/ipc/src/tcp_server.rs:21-80`, wired at `crates/daemon/src/main.rs:61-71`
- **Evidence:** `TcpServer::run` calls `accept_async(stream)` and then `serve_connection(ws, handle)` with no credential or Origin validation. The legacy `UiToCore::Auth { token }` envelope is explicitly ignored (`crates/ipc/src/connection/client.rs:190-193`). The command surface includes `DownloadFile { destination }` (arbitrary filesystem write), `UploadFiles { paths }` (arbitrary file read/exfiltration), `Delete`, `ChangePassword` and `UnlockVault`. The Unix socket is protected by `0600` permissions (`crates/ipc/src/socket.rs:38-39`); the TCP endpoint has no equivalent. Browsers permit cross-origin WebSocket connections, so a malicious page can reach `ws://127.0.0.1:<port>` while `--ws-listen` is enabled; binding non-loopback exposes it to the network.
- **Verify:** integration test that connects to the TCP listener with no credentials and submits a command, asserting it is dispatched today (and rejected after the fix).
- **Fix:** require a per-daemon bearer token (written to a user-only-readable file, sent in the first envelope), validate `Origin`, and default the bind address to loopback with an explicit warning when overridden.
- **Owner decision (2026-12-17):** deprioritized. The TCP endpoint is not used yet because the browser client is still being implemented; revisit before shipping the browser client.
- **Confirmed by:** two independent reviewers (daemon/desktop quality, core quality).

---

### SEC-03 · MEDIUM · open · E2
**Data dir, SQLite DB and decrypted thumbnail cache are created with default (umask) permissions**

- **Where:** `crates/app/src/bootstrap.rs:48-52`, `crates/app/src/ports.rs:87-96`, `crates/app/src/commit.rs:60-69`
- **Evidence:** `create_dir_all(data_dir)` and the SQLite file and thumbnail cache inherit umask (typically `0755`/`0644`). The cache contains decrypted inline thumbnails of user media and the DB contains vault metadata; on multi-user machines any local user can read them. The IPC socket is correctly `0600`, so file permissions are inconsistent with the project's own threat model.
- **Verify:** integration test that bootstraps a data dir and asserts Unix mode `0o700` for directories and `0o600` for files; today `stat -c %a` reports the umask defaults.
- **Fix:** create with `DirBuilderExt::mode(0o700)` / `OpenOptionsExt::mode(0o600)` (or `chmod` after creation on Unix).

---

### SEC-04 · MEDIUM · fixed · E2
**WebSocket message size limit is enforced only after 64 MiB is buffered**

- **Where:** `crates/ipc/src/connection/client.rs:19,73`, `crates/ipc/src/server.rs:89`, `crates/ipc/src/tcp_server.rs:68`, `crates/ipc/src/client.rs:54,69`
- **Evidence:** the app-level check (`MAX_MESSAGE_SIZE`, 1 MiB) runs on the parsed text, but servers and clients accept with tungstenite defaults (`max_message_size = 64 MiB`, `max_frame_size = 16 MiB`). With `max_connections = 64` (`crates/daemon/src/main.rs:54,64`) a misbehaving or hostile client can force multiple GiB of buffering before any app check runs.
- **Verify:** send a 2 MiB frame to the socket and observe it is buffered and only then rejected by the app check.
- **Fix:** `accept_async_with_config` / `client_async_with_config` with `max_message_size = 1 MiB` and `max_frame_size = 1 MiB`.
- **Fix applied:** shared `websocket_config()` in `crates/ipc/src/connection/mod.rs` caps both at `MAX_MESSAGE_SIZE` and is used by both servers and both client connect paths. `cargo test -p ipc` passes.

---

### SEC-05 · MEDIUM · open · E2
**UI keeps passwords and recovery keys in plain `String` signals**

- **Where:** `crates/ui-nsh/src/components/settings/context.rs:18-22`, `crates/ui-nsh/src/components/settings/actions.rs:94,147`, `crates/ui-nsh/src/components/settings/recovery.rs:126,158`
- **Evidence:** `current_password`, `new_password`, `vault_password` and `pending_keys: Signal<Option<Vec<String>>>` are plain strings. `actions.rs:94` copies recovery keys out of `SecretString` into plain `String`s, and `:147` clears them only on a successful save. Closing the dialog via "Later" (`recovery.rs:126,158`) leaves the keys in memory indefinitely.
- **Fix:** hold `Zeroizing<String>`/`SecretString` in the signals and clear `pending_keys` when the dialog closes.
- **Cross-ref:** MEM-10.

---

### SEC-06 · LOW · open · E2
**Sensitive buffers that are not zeroized on drop**

- **Where:** `crates/crypto/src/secret.rs:69-73` (`SecretBytes::into_vec` escapes zeroize-on-drop; currently unused), `crates/crypto/src/container/streaming.rs:12` (`ContainerEncoder.pending` holds plaintext with no `ZeroizeOnDrop`), `crates/storage/src/download/mod.rs:42-48,62-89` (`DownloadOutcome.plaintext`, `VecSink`), `crates/storage/src/download/window.rs:42-59`, `crates/vault/src/stored.rs:97-99,163-164` (`compressed`/`logical` vault plaintext).
- **Evidence:** these values are decrypted plaintext or key material held in ordinary `Vec<u8>`/`String` buffers; dropping them leaves the bytes in freed memory.
- **Fix:** derive `ZeroizeOnDrop` on encoder state, wrap decode intermediates in `Zeroizing`, write plaintext straight to the sink/file, and remove or change `into_vec` to return `Zeroizing<Vec<u8>>`.
