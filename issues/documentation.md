# Documentation

Prefix `DOC`. Docs that disagree with the code, or code that is undocumented.

---

### DOC-01 · HIGH · open · E1
**The "development profile" (`unifs-dev` / `UnifsDev`) and `RuntimeProfile` do not exist in the code**

- **Where:** `docs/src/getting-started.md:71-72,96-97`, `docs/src/concepts/configuration.md:15,19-22,45,177`, `docs/src/data-layout.md:50-53,98-106`, `docs/src/glossary.md:137`
- **Docs claim:** development builds with `dev-local-provider` use separate `unifs-dev`/`UnifsDev` config and data directories "so a development vault never mixes with a real one"; `RuntimeProfile::Cloud.config_path()` exists and a test pins `app::config_path()` equal to it.
- **Code reality:** `crates/app/src/config_file.rs:65-113` always returns `unifs` (or `Unifs` on macOS), with no feature or profile branch. `crates/app/src/config_file/tests.rs:133-134` only asserts the file name is `config.toml`. `crates/app/src/bootstrap.rs:77` puts `local-provider/` directly in the normal data directory.
- **Verify:** `rg 'unifs-dev|UnifsDev|RuntimeProfile' crates/` → no matches (run on 2026-12-17).
- **Fix:** delete the Dev config/data columns, the `RuntimeProfile` references and the glossary entry, or implement the profile split and add the claimed test. As written the docs promise isolation that does not exist.

---

### DOC-02 · MEDIUM · fixed · E2
**Default log level is documented as `warn`; both binaries default to `info`**

- **Where:** `README.md:101`, `docs/src/getting-started.md:82`
- **Code reality:** `crates/daemon/src/main.rs:23-24` and `crates/ui-nsh/src/logging.rs:4` use `EnvFilter::new("info")` as the fallback.
- **Fix:** change both docs to `info`, or change the code if `warn` is intended.
- **Fix applied:** `README.md` and `docs/src/getting-started.md` now say `info`.

---

### DOC-03 · MEDIUM · fixed · E2
**`[local] authorize_delay_ms` is documented as controlling the dev provider delay, but nothing reads it**

- **Where:** `config.toml.example:59-62`, `docs/src/getting-started.md:63`, `docs/src/concepts/configuration.md:109`, `docs/src/data-layout.md:66`, `docs/src/crates/provider-local.md:283`, `docs/src/crates/app.md:322,337`
- **Code reality:** `LoadedConfig.local_authorize_delay_ms` is produced at `crates/app/src/config_file.rs:206` and its only consumers are tests asserting parsing (`crates/app/src/config_file/tests.rs:141-175`). `crates/app/src/bootstrap.rs:42,84` passes a hard-coded `LOCAL_AUTHORIZE_DELAY_MS = 0` to the dev factory; only tests pass a delay directly.
- **Fix:** pass `loaded.local_authorize_delay_ms` in `bootstrap_daemon`, or document the key as parsed-but-unused and stop claiming it delays authorization.
- **Fix applied:** `bootstrap_daemon` now passes `loaded.local_authorize_delay_ms` to the dev factory instead of the hard-coded `0` (`crates/app/src/bootstrap.rs`).

---

### DOC-04 · MEDIUM · open · E2
**`ui-cli` page and Getting started describe the wrong CLI**

- **Where:** `docs/src/crates/ui-cli.md:5,46,55-56,72-74,81,86`, `docs/src/getting-started.md:53`
- **Docs claim:** 24 subcommands; `Cli` has `--config` and `--data-dir`; a `local-provider` Cargo feature exists that installs a dev factory.
- **Code reality:** `crates/ui-cli/src/cli.rs:24-123` defines **25** subcommands (the docs' list omits `ResolvePath`); `Cli` at `:9-15` has only a global `--socket`; `crates/ui-cli/Cargo.toml` has no `[features]` section at all (`provider-api`/`provider-local` are dev-dependencies at `:27-28`). The CLI's own error text at `crates/ui-cli/src/commands/connect_account.rs:46` suggests `--features local-provider`, which Cargo rejects.
- **Fix:** say 25, add `ResolvePath`, remove `--config`/`--data-dir` and the feature claim, and fix the CLI error message.

---

### DOC-05 · MEDIUM · open · E2
**README attributes daemon/client options to the wrong binaries and contradicts itself**

- **Where:** `README.md:79-84`
- **Docs claim:** clients accept `--socket` (default `$XDG_RUNTIME_DIR/unifs.sock`, `UNIFS_SOCKET`) and `--data-dir` (default OS data dir, `UNIFS_DATA_DIR`), then says "Clients only talk to the daemon socket".
- **Code reality:** `--data-dir`/`UNIFS_DATA_DIR` exist only on `unifsd` (`crates/daemon/src/main.rs:12-19`); `unifs-cli` has only `--socket` (`crates/ui-cli/src/cli.rs:10-11`); `unifs-ui` parses no arguments (`crates/ui-nsh/src/main.rs:6-23`) and ignores `UNIFS_SOCKET` (`crates/ui-nsh/src/services/daemon.rs:131` calls `ipc::default_socket_path()`). The socket default also falls back to the temp directory (or Application Support on macOS) when `XDG_RUNTIME_DIR` is unset (`crates/ipc/src/socket.rs:24-35`).
- **Fix:** split into "unifsd options" and "unifs-cli options", state that the desktop app has no flags, and mention the fallbacks.

---

### DOC-06 · MEDIUM · open · E2
**README gives two different SQLite paths; one has a non-existent `unifs_dir` component**

- **Where:** `README.md:73` vs `README.md:67`
- **Docs claim:** `unifsd` opens `<data>/unifs_dir>/unifs.sqlite` at line 73, while line 67 says `<data>/unifs.sqlite`.
- **Code reality:** `crates/app/src/bootstrap.rs:59` uses `data_dir.join("unifs.sqlite")`; `docs/src/data-layout.md:74` agrees. No `unifs_dir` exists anywhere.
- **Fix:** change line 73 to `<data>/unifs.sqlite`.

---

### DOC-07 · MEDIUM · fixed · E1
**`KNOWN_ISSUES.md` header count is wrong and several entries no longer match the code**

- **Where:** `KNOWN_ISSUES.md:7,30,34,36`
- **Docs claim:** "Count: 6 open issues (1 medium, 5 low)" and "Every entry below is checked against the current source tree".
- **Code reality:** seven entries are listed (#1 medium; #4, #8, #9, #10, #19, #20 low) → the count is 7 (1 medium, 6 low) unless #19 is deleted, in which case 6 is right again. #19's 50 ms poller no longer exists (see KNOWN-06). #20 points at `crates/ipc/src/server.rs` but the retry loop is `crates/ipc/src/connection/guard.rs:11-33`. #9 points at `snapshot.rs:25` but `MAX_ROTATION_CONVERGENCE` is at `crates/app/src/vault_rotation/snapshot.rs:12` (used at `:96`).
- **Verify:** `rg -n 'sleep' crates/ipc/src` → no matches (run on 2026-12-17).
- **Fix:** recount, remove #19, correct the #9/#20 locations. Details in [known-issues.md](known-issues.md).
- **Fix applied:** `KNOWN_ISSUES.md` now lists six entries (#1, #4, #8, #9, #10, #20) matching its header, with #19 deleted and the #9/#20 locations corrected.

---

### DOC-08 · MEDIUM · open · E2
**Twenty code-path references across fifteen book pages point at files that no longer exist**

- **Where (module files became directories):**
  - `docs/src/open-questions.md:20`, `docs/src/concepts/recovery-keys.md:125`, `docs/src/concepts/key-hierarchy.md:105`, `docs/src/concepts/unified-drive.md:135` → `crates/app/src/vault_create.rs` (now `vault_create/`)
  - `docs/src/crates/sync.md:21`, `docs/src/crates/app.md:168` → `crates/app/src/vault_rotation.rs`, `vault_recovery.rs` (now directories)
  - `docs/src/runtime.md:58,105,111,178`, `docs/src/concepts/ui-bus.md:39,146,155`, `docs/src/concepts/error-model.md:134,162,176`, `docs/src/crates/ui-nsh.md:31` → `crates/ui-nsh/src/services/protocol_ui.rs` (now `services/protocol_ui/`)
  - `docs/src/concepts/error-model.md:163` → `crates/ui-nsh/src/app.rs` (now `app/`)
  - `docs/src/concepts/recovery-keys.md:130`, `docs/src/flows/vault-key-rotation.md:13`, `docs/src/flows/password-change.md:13`, `docs/src/concepts/vault-key-rotation.md:126` → `crates/ui-nsh/src/components/settings.rs` (now `components/settings/`)
  - `docs/src/flows/delete.md:129` → `crates/ui-nsh/src/components/file_browser.rs` (now `components/file_browser/`)
  - `docs/src/flows/account-removal.md:7` → `crates/ui-nsh/src/shell/accounts_view.rs` (no `shell/`; likely `components/accounts.rs`)
  - `KNOWN_ISSUES.md:50,52,54` still cite `crates/app/src/vault_create.rs`.
- **Fix:** update to the directory module path (`.../mod.rs`) or the actual new file.

---

### DOC-09 · MEDIUM · open · E2
**Public command/query counts are understated, and one command is undocumented**

- **Where:** `docs/src/crates/protocol.md:54,59`, `docs/src/glossary.md:39`, `docs/src/crates/app.md:246`
- **Docs claim:** `Command` is "the 19 operations"; `Query` is "the 10 read requests"; the glossary repeats 19.
- **Code reality:** `crates/protocol/src/command.rs:10-31` has **20** `Command` variants including `LabelOperation`, which appears nowhere in `docs/src`. `crates/protocol/src/query.rs:11-24` has **12** queries (`docs/src/concepts/ui-bus.md:58` and `docs/src/glossary.md:117` correctly say 12). `app.md:246` omits `ResolvePath` and `ListOperationsDetailed` from its query list.
- **Fix:** use 20/12, document `LabelOperation`, and add the two missing queries to the `app` page.

---

### DOC-10 · MEDIUM · open · E2
**`app` page says the crate has no Cargo features**

- **Where:** `docs/src/crates/app.md:293`
- **Docs claim:** "Cargo features: none. The crate exposes no feature flags."
- **Code reality:** `crates/app/Cargo.toml:12-13` declares `dev-local-provider = []`, documented in `docs/src/concepts/testing.md:136` and `docs/src/crates/daemon.md:30`.
- **Fix:** list `dev-local-provider` and its effect.

---

### DOC-11 · MEDIUM · open · E2
**No crate-level rustdoc exists in any of the 21 workspace crates**

- **Where:** `crates/*/src/lib.rs`, `crates/daemon/src/main.rs`, `crates/ui-cli/src/main.rs`, `crates/ui-nsh/src/main.rs`
- **Docs claim:** `README.md:128` and `docs/src/introduction.md:5` present rustdoc (`cargo doc --workspace --no-deps`) as the API reference.
- **Code reality:** no `lib.rs`/`main.rs` has a `//!` crate-level block; only 11 `///` item comments exist outside tests, all in `ui-nsh`. Every rustdoc landing page is empty of purpose/usage information.
- **Fix:** add a short crate-level `//!` line per crate. This conflicts with the `no-comments` rule in `AGENTS.md`, so the policy needs an explicit decision (rustdoc is documentation, not an implementation comment).

---

### DOC-12 · LOW · open · E2
**Windows config paths and keyring support are documented but not implemented**

- **Where:** `docs/src/crates/app.md:324` (`APPDATA/Unifs on Windows`), `docs/src/crates/credstore.md:46,131,151`, `docs/src/crates/oauth-pkce.md:143,229`, `docs/src/concepts/ports-and-injection.md:104`
- **Code reality:** `crates/app/src/config_file.rs:94-113` has only macOS and non-macOS branches; `crates/support/src/lib.rs:3-4` rejects Windows builds; `crates/credstore/src/lib.rs:4-13` gates `KeyringCredStore` to Linux/macOS.
- **Fix:** remove Windows from these pages, or implement and document it.

---

### DOC-13 · LOW · open · E2
**`provider-local` page claims a legacy root rename that does not exist**

- **Where:** `docs/src/crates/provider-local.md:279`
- **Docs claim:** legacy root `<data dir>/mock-provider` is renamed on first start.
- **Code reality:** `crates/provider-local/src/factory/mod.rs:96-99` renames only the legacy state file `mock-state` to `local-state` inside the existing root (as `docs/src/data-layout.md:81` correctly says). No `mock-provider` string exists outside this doc line.
- **Fix:** delete the row or describe the state-file rename.

---

### DOC-14 · LOW · open · E2
**Fallback directories are documented as `<temp>/unifs`, but the code uses a relative `unifs`**

- **Where:** `docs/src/concepts/configuration.md:22`, `docs/src/data-layout.md:53`
- **Code reality:** `crates/app/src/config_file.rs:91,112` return `PathBuf::from("unifs")`. Only the IPC socket falls back to `std::env::temp_dir()` (`crates/ipc/src/socket.rs:34`).
- **Fix:** document the relative fallback, or change the code to use the temp dir.

---

### DOC-15 · LOW · open · E2
**Testing page cites a coverage gate that is not in `AGENTS.md`**

- **Where:** `docs/src/concepts/testing.md:149`
- **Docs claim:** "at least 85% line coverage; this is a stated gate in `AGENTS.md`".
- **Reality:** the repository `AGENTS.md` has no coverage statement, and the CI coverage job (`.github/workflows/ci.yml:193-214`) uploads `lcov.info` with no threshold.
- **Fix:** state the real policy and where it is enforced, or remove the number.

---

### DOC-16 · LOW · open · E2
**`dev-local-provider` is described as debug-only and refused in release, but has no such guard**

- **Where:** `docs/src/data-layout.md:100`, `docs/src/crates/daemon.md:30`, `docs/src/concepts/testing.md:136`, `docs/src/glossary.md:54`
- **Code reality:** `crates/app/src/bootstrap.rs` guards only on `#[cfg(feature = "dev-local-provider")]`; there is no `debug_assertions` check or `compile_error!` for release.
- **Fix:** add the release guard or drop "debug"/"refused in release" from the docs.

---

### DOC-17 · LOW · open · E2
**Broken rustdoc link, and the generated API tree is stale**

- **Where:** `docs/src/crates/ui-cli.md:54` → `../api/unifs_cli/fn.main.html`
- **Reality:** the target does not exist. `docs/src/api` also contains removed crates (`ui_gpui/`, `unifs_desktop/`) and lacks pages for `ipc`, `daemon`, `ui_nsh` and any CLI crate.
- **Fix:** regenerate with `./docs/update-api.sh`.

---

### DOC-18 · LOW · open · E2
**Architecture dependency graph is incomplete against the manifests**

- **Where:** `docs/src/architecture.md:46-128`
- **Docs claim:** solid edges are workspace dependencies, dotted edges are optional local-provider features.
- **Code reality:** missing direct edges include `ipc → protocol`, `ipc → types`, `ui-cli → types`, `ui-nsh → types`, and all dev-only edges (`app → testkit`, `storage/sync → provider-local`, `ui-cli → app/provider-local`). There are no dotted edges at all despite the legend.
- **Fix:** regenerate from the manifests, or label it a simplified view and draw the optional/dev edges as dotted.

---

### DOC-19 · LOW · open · E2
**Four crate pages lack the dependency-graph section that the generator script expects**

- **Where:** `docs/src/crates/daemon.md`, `ipc.md`, `ui-cli.md`, `ui-nsh.md`
- **Reality:** 17 of 21 crate pages contain `## Dependency graph`; these four do not, although `docs/insert-dep-graphs.py` is designed to insert it into every crate page. Their overall page structure is inconsistent too.
- **Fix:** run `insert-dep-graphs.py` or normalize the crate page template.

---

### DOC-20 · LOW · open · E2
**Several identifiers named in the book do not exist in the code**

- `docs/src/data-layout.md:79`: `prepare_data_dir`; actual function is `bootstrap_daemon` (`crates/app/src/bootstrap.rs:49`).
- `docs/src/flows/upload.md:7`: `FileDialogs` port, `UploadSelection`, `FileMetadata` port; the UI uses `nsh_core::file_dialog::{OpenDialog, SaveDialog}` (`crates/ui-nsh/src/components/file_browser/actions.rs:3`).
- `docs/src/flows/download.md:7`: `FileDialogs` port.
- `docs/src/flows/sync-poll-and-conflict.md:124`: `SyncModel::line`; no `SyncModel` exists.
- **Fix:** rename to actual APIs or describe behavior without backticked identifiers.

---

### DOC-21 · LOW · open · E2
**`open-questions.md` refers to a `KNOWN_ISSUES` entry that no longer exists**

- **Where:** `docs/src/open-questions.md:61`
- **Claim:** "Entry 15 points at `crates/app/src/builder/mod.rs`."
- **Reality:** `KNOWN_ISSUES.md` has entries 1, 4, 8, 9, 10, 19, 20 only; entry 15 was deleted under the file's "delete fixed entries" policy.
- **Fix:** remove the stale cross-reference.

---

### DOC-22 · LOW · open · E2
**`AGENTS.md` is a tool catalog, not repository conventions, and it routes to git-ignored files**

- **Where:** tracked `AGENTS.md`, referenced at `README.md:129`
- **Docs claim:** README calls `AGENTS.md` "repository working rules and conventions".
- **Reality:** the tracked file is a bagent-managed ECC catalog entrypoint whose routing table points exclusively into `.agents/`, which `.gitignore:34` excludes, so a fresh clone cannot follow any route. It contains no Unifs build/test/architecture conventions, and its "no comments whatsoever" rule conflicts with the existing rustdoc comments and the README's rustdoc promise.
- **Fix:** keep a project-owned `AGENTS.md` with real conventions (or generate the bagent catalog as an untracked file), and reconcile the no-comments rule with rustdoc.

---

### DOC-23 · LOW · open · E2
**README omits the daemon's TCP listener flag**

- **Where:** `README.md:81-84` vs `docs/src/crates/daemon.md:22`
- **Reality:** `unifsd` also accepts `--ws-listen` / `UNIFS_WS_LISTEN` (`crates/daemon/src/main.rs:18-19,61-70`), documented only in the daemon crate page.
- **Fix:** add it to the daemon options (or point to `unifsd --help`).

---

### DOC-24 · LOW · open · E2
**Line-number anchors have drifted after the module splits**

- **Examples:** `docs/src/runtime.md:9` gives `builder/mod.rs:172-273` for the builder, but `build` is `:173-288`; `runtime.md:12` places the tokio runtime at `:199-202`, which is actually the GDrive factory branch (`:187-198`) while the runtime is built at `:213-216`; `docs/src/crates/app.md:168,335` cite the old `vault_rotation.rs`.
- **Fix:** prefer symbol names over line numbers, or re-audit anchors after the split.
