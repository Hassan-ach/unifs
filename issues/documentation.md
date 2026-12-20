# Documentation

Prefix `DOC`. Docs that disagree with the code, or code that is undocumented.

---

### DOC-04 · MEDIUM · partial · E2
**`ui-cli` page and Getting started describe the wrong CLI**

- **Where:** `docs/src/crates/ui-cli.md:5,46,55-56,72-74,81,86`, `docs/src/getting-started.md:53`
- **Docs claim:** 24 subcommands; `Cli` has `--config` and `--data-dir`; a `local-provider` Cargo feature exists that installs a dev factory.
- **Code reality:** `crates/ui-cli/src/cli.rs:24-123` defines **25** subcommands (the docs' list omits `ResolvePath`); `Cli` at `:9-15` has only a global `--socket`; `crates/ui-cli/Cargo.toml` has no `[features]` section at all (`provider-api`/`provider-local` are dev-dependencies at `:27-28`). The CLI's own error text at `crates/ui-cli/src/commands/connect_account.rs:46` suggests `--features local-provider`, which Cargo rejects.
- **Fix:** say 25, add `ResolvePath`, remove `--config`/`--data-dir` and the feature claim, and fix the CLI error message.
- **Remaining (2026-12-20):** counts, `--socket`-only and "no Cargo features" are now correct, but `docs/src/crates/ui-cli.md:28` still shows a flat command enum while `crates/ui-cli/src/cli.rs:24-101` has 11 nested top-level variants with different leaf names.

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

### DOC-11 · MEDIUM · open · E2
**No crate-level rustdoc exists in any of the 21 workspace crates**

- **Where:** `crates/*/src/lib.rs`, `crates/daemon/src/main.rs`, `crates/ui-cli/src/main.rs`, `crates/ui-nsh/src/main.rs`
- **Docs claim:** `README.md:128` and `docs/src/introduction.md:5` present rustdoc (`cargo doc --workspace --no-deps`) as the API reference.
- **Code reality:** no `lib.rs`/`main.rs` has a `//!` crate-level block; only 11 `///` item comments exist outside tests, all in `ui-nsh`. Every rustdoc landing page is empty of purpose/usage information.
- **Fix:** add a short crate-level `//!` line per crate. This conflicts with the `no-comments` rule in `AGENTS.md`, so the policy needs an explicit decision (rustdoc is documentation, not an implementation comment).

---

### DOC-12 · LOW · partial · E2
**Windows config paths and keyring support are documented but not implemented**

- **Where:** `docs/src/crates/app.md:324` (`APPDATA/Unifs on Windows`), `docs/src/crates/credstore.md:46,131,151`, `docs/src/crates/oauth-pkce.md:143,229`, `docs/src/concepts/ports-and-injection.md:104`
- **Code reality:** `crates/app/src/config_file.rs:94-113` has only macOS and non-macOS branches; `crates/support/src/lib.rs:3-4` rejects Windows builds; `crates/credstore/src/lib.rs:4-13` gates `KeyringCredStore` to Linux/macOS.
- **Fix:** remove Windows from these pages, or implement and document it.
- **Remaining (2026-12-20):** `docs/src/concepts/oauth-pkce.md:153,255` still claims Windows keyring support; `crates/credstore/src/lib.rs:4-7` gates the keyring to Linux/macOS.

---

### DOC-15 · LOW · partial · E2
**Testing page cites a coverage gate that is not in `AGENTS.md`**

- **Where:** `docs/src/concepts/testing.md:149`
- **Docs claim:** "at least 85% line coverage; this is a stated gate in `AGENTS.md`".
- **Reality:** the repository `AGENTS.md` has no coverage statement, and the CI coverage job (`.github/workflows/ci.yml:193-214`) uploads `lcov.info` with no threshold.
- **Fix:** state the real policy and where it is enforced, or remove the number.
- **Remaining (2026-12-20):** the 85%/AGENTS.md claim is gone, but `docs/src/concepts/testing.md:214` now says the workflow sets no coverage threshold while `.github/workflows/coverage.yml:44` runs with `--fail-under-lines 80`.

---

### DOC-17 · LOW · partial · E2
**Broken rustdoc link, and the generated API tree is stale**

- **Where:** `docs/src/crates/ui-cli.md:54` → `../api/unifs_cli/fn.main.html`
- **Reality:** the target does not exist. `docs/src/api` also contains removed crates (`ui_gpui/`, `unifs_desktop/`) and lacks pages for `ipc`, `daemon`, `ui_nsh` and any CLI crate.
- **Fix:** regenerate with `./docs/update-api.sh`.
- **Remaining (2026-12-20):** the broken link is gone, but `docs/src/api/` still contains removed crates and lacks pages for `ipc`, `daemon`, `ui_nsh` and the CLI crates.

---

### DOC-18 · LOW · partial · E2
**Architecture dependency graph is incomplete against the manifests**

- **Where:** `docs/src/architecture.md:46-128`
- **Docs claim:** solid edges are workspace dependencies, dotted edges are optional local-provider features.
- **Code reality:** missing direct edges include `ipc → protocol`, `ipc → types`, `ui-cli → types`, `ui-nsh → types`, and all dev-only edges (`app → testkit`, `storage/sync → provider-local`, `ui-cli → app/provider-local`). There are no dotted edges at all despite the legend.
- **Fix:** regenerate from the manifests, or label it a simplified view and draw the optional/dev edges as dotted.
- **Remaining (2026-12-20):** normal edges and some dev edges are drawn; compared with `cargo metadata --no-deps`, 9 dev edges are still missing (e.g. `app -.-> ipc`, `support -.-> crypto`, `types -.-> provider_local`).

---

### DOC-19 · LOW · open · E2
**Four crate pages lack the dependency-graph section that the generator script expects**

- **Where:** `docs/src/crates/daemon.md`, `ipc.md`, `ui-cli.md`, `ui-nsh.md`
- **Reality:** 17 of 21 crate pages contain `## Dependency graph`; these four do not, although `docs/insert-dep-graphs.py` is designed to insert it into every crate page. Their overall page structure is inconsistent too.
- **Fix:** run `insert-dep-graphs.py` or normalize the crate page template.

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

### DOC-24 · LOW · partial · E2
**Line-number anchors have drifted after the module splits**

- **Examples:** `docs/src/runtime.md:9` gives `builder/mod.rs:172-273` for the builder, but `build` is `:173-288`; `runtime.md:12` places the tokio runtime at `:199-202`, which is actually the GDrive factory branch (`:187-198`) while the runtime is built at `:213-216`; `docs/src/crates/app.md:168,335` cite the old `vault_rotation.rs`.
- **Fix:** prefer symbol names over line numbers, or re-audit anchors after the split.
- **Remaining (2026-12-20):** `docs/src/runtime.md:9` cites `builder/mod.rs:173-281` but `build` is `crates/app/src/builder/mod.rs:180-293`, and `runtime.md:12` cites `:213-216` for the tokio runtime while it is built at `:223-226`. The old `vault_rotation.rs` references are gone.
