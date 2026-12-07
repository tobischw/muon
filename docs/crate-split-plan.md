# Plan: split `muon-core` into protocol, IO, harness, Chamber, extensions and core

I only read the code; nothing was edited. I re-measured the tree because other agents are still changing it. Your numbers for `provider/` and `tools/` hold. Some others have drifted: `engine/` now names `chamber` in 25 files (not 20), `runners` in 15 (not 9) and `preferences` in 29. `chamber` names `engine` in 4 files (`client.rs`, `wire.rs`, `host.rs`, `redact.rs`). New files keep appearing (for example `engine/e2e/shared_context.rs`), so Step 0 re-measures before starting.

---

## Decisions

### Final crate graph

```
muon-protocol    serde, ts-rs                                  ~5.5k lines
muon-io          reqwest, tokio                                ~0.7k   (new)
muon-harness     → protocol, io                                ~30k
muon-chamber     → protocol, io                                ~12k
muon-extensions  → protocol, io, harness, chamber              ~8k
muon-core        → all of the above                            ~70k
src-tauri, muon-runner → muon-core only (core stays the facade)
muon-relay       unchanged (it has no internal dependencies today)
```

### How this differs from your table, and why

1. **New `muon-io` crate** (`net.rs`, `http_guard.rs`, `write_atomic` and `OWNER_ONLY`).
   - The harness needs them: `provider/http.rs:17-18` and `mcp/add.rs:13`.
   - Chamber needs them too: `sso/*`, `members.rs:31` and `audit.rs:18`.
   - Neither of those two crates should depend on the other. This is three files with no new external dependencies.
2. **`muon-extensions` depends on the harness and Chamber, not on the protocol alone.**
   - Manifests declare hooks, MCP servers, providers, model profiles, provider tools and skills. Their types live in the harness: `HookSpec`, `FailClosed`, `ServerSpec`, `McpServerDecl`, `ModelProfile`, `ServerToolRequest` and `SkillRoot`.
   - Validation also uses harness rules: `insecure_http`, `is_muon_key_name`, `is_offerable_rule`, `check_file_glob` and `SERVER_TOOL_NAMES`.
   - Team and runner-profile checks use Chamber's limits: `invites::MAX_USES`, `sso::secure_url`, `sso::browser::RESERVED_PARAMS` and `relay::parse`.
   - The reverse direction would make the harness know about the extension system.
3. **`muon-extensions` holds only the package contract.**
   - `Registry` stays in core because it needs `Store`, preferences and managed.json.
   - The marketplace client, settings migration and `summary.rs` also stay in core.
4. **`muon-protocol` also gets two wire layers the UI never sees.**
   - `turn.rs` takes the types from `engine/turns/mod.rs`. `runner.rs` takes `runners/wire.rs` plus `auth::Identity`.
   - Both the harness and Chamber need them, and neither may depend on the other.
   - They sit outside `protocol.rs` and outside `protocol/`, so the fingerprint and the generated TypeScript don't change.
5. **The Chamber client moves; the Chamber host stays in core.**
   - `chamber/host*` and `chamber/redact.rs` serve projects from the `Engine`, so they stay in core.
   - The traits the client implements move into `muon_chamber::link`: `Transport`, `LinkError`, `Subscription`, `SharedTransport`, `Connector`, `PinnedHost`, `Waiting`, `Admission` and `OpenUrl`.
6. **The loop gets a second seam, `LoopAgent`** (the agent side), next to `TurnHost` (the project side).
   - These stay in core: subagents (`delegate.rs`), the thread-turn lifecycle (hooks, checkpoints, auto-commit, titles in `runner.rs`), `LocalTurnHost` and the engine-level tools.

### Techniques

- **Untangle inside `muon-core` first, then move.**
  - Each cycle fix is an ordinary in-crate refactor that builds and tests on its own.
  - The physical move is then `git mv` plus a few path edits.
- **Crate-root aliases keep the moved code's paths working.**
  - Each new `lib.rs` has private imports such as `use muon_protocol as protocol;` and `use muon_io::{http_guard, net};`.
  - So `crate::protocol::X` and `crate::net::...` still resolve in moved files, and git records the moves as renames.
  - `muon-core/src/lib.rs` does the same with `use muon_harness::{provider, tools, …};`.
  - **Keep these aliases permanently.** They are each crate's imports of its siblings, under the names the code already uses.
- **`muon-core` stays the facade.**
  - `pub use muon_protocol as protocol;`
  - `chamber/mod.rs` becomes `pub use muon_chamber::*;` plus the host glue.
  - `extensions/mod.rs` becomes `pub use muon_extensions::*;` plus the registry.
  - src-tauri needs no edits. muon-runner needs 4 changed lines (Step 6a).
- **Test helpers that cross a crate line go behind a `testing` feature,** which muon-core's dev-dependency turns on.

---

## The gate: run after every step and sub-step

```sh
export CARGO_TARGET_DIR=target/split            # this task's own target dir (CLAUDE.md)
cargo build --workspace
cargo clippy --workspace --all-targets -- -D warnings      # what CI runs
cargo test --workspace --no-fail-fast
cargo test -p <each crate the step touched>     # alone: a workspace run unifies features and hides a missing one
git diff --exit-code -- crates/muon-core/src/engine/e2e/snapshots/
pnpm gen:protocol && git diff --exit-code -- src/lib/protocol.generated.ts src/lib/__fixtures__/protocol
cargo test --workspace -- --list --format terse 2>/dev/null | grep -c ': test$'   # never below the baseline
rustfmt --edition 2024 <files you edited>        # on module roots (lib.rs, mod.rs) use --check only
```

- Run `pnpm exec tsc --noEmit && pnpm test` when a step touches TypeScript, Vite or generated files (Steps 1a and 8).
- Never set `MUON_UPDATE_SNAPSHOTS`.
- If the user wants commits, make each sub-step one commit. Commit `Cargo.lock` with it: CI and the Dockerfile build with `--locked`.

---

## 1. The real dependency graph today

### Module-level edges (counted from `crate::` references)

| From | To |
|---|---|
| `provider` | `protocol`, `net`, `http_guard`, `tools` (tests only: `tools::definition`), **`extensions`** |
| `tools` | `protocol`, `processes`, `assets`, `skills`, `child_env` |
| `assets` | `tools::Roots`, `image_fit`, `attachments` (a cycle inside the future harness: they move together) |
| `attachments` | `protocol`, `image_fit`, `assets` |
| `skills` | **`extensions`** |
| `processes` | `protocol`, `child_env` |
| `mcp` | `tools`, `hooks`, `child_env`, `attachments`, `assets`, `provider` (tests), **`extensions`** ×2, **`store`** |
| `hooks` | `protocol`, `mcp`, `child_env`, `processes`, **`extensions`** (`mcp` and `hooks` form a cycle: they move together) |
| `permissions` | `tools`, `pending`, `mcp`, `hooks`, **`extensions`** |
| loop (`runner.rs::drive`, `compaction/*`, `step_stream.rs`) | **`Inner`/`Agent`**, **`preferences`**, **`engine::tasks`**, `turns::local` |
| `chamber` | **`runners`** (7 files), **`engine`** (4), **`store`**, **`preferences`**, **`avatar`**, `profile`, `http_guard`, `net`, **`build_info`** |
| `runners` | `engine` (12), `chamber`, `store`, `git`, `preferences` (all of it stays in core) |
| `extensions` | `mcp`, `hooks`, `provider`, `skills`, `permissions`, **`preferences`**, **`prompt`**, **`store`**, **`managed`**, **`chamber`**, **`layout`**, `net` |
| `preferences` | `provider::ModelProfile`, `runners::RunnerEntry`, `managed` (stays in core) |
| `store` | `permissions::ProjectRules`, `preferences`, `managed`, `history` (stays in core) |

### Edges that block the split, and their fixes

| # | Edge | Where | Item | Fix | Step |
|---|---|---|---|---|---|
| 1 | provider → extensions | `provider/registry.rs:20` | `ExtensionProvider` (plain data) | Move it down and rename it `provider::ContributedProvider`. Extensions build it. | 2a |
| 2 | skills → extensions | `skills.rs:12` | `ExtensionSkillRoot` | Move it down as `skills::SkillRoot`, with the same fields. | 2b |
| 3 | mcp → extensions | `mcp/project_file.rs:23` | `manifest::McpServerDecl` (the `.mcp.json` shape) | Move it into `mcp/project_file.rs`. `extensions/manifest.rs` adds `pub use crate::mcp::McpServerDecl;`. | 2c |
| 4 | hooks → extensions | `hooks/project_file.rs:18` | `claude_matcher` (`claude_plugin::muon_matcher`) | Move the function into `hooks/mod.rs` as `pub fn claude_matcher`. `claude_plugin.rs` calls it. | 2d |
| 5 | mcp → extensions | `mcp/secrets.rs:18` | `USER_MCP` | Add `pub const USER_MCP: &str = "user.mcp"` in `mcp/secrets.rs`. `extensions/user_mcp.rs` uses `pub use crate::mcp::secrets::USER_MCP as ID;`. | 2e |
| 6 | permissions → extensions | `permissions/external_files.rs:12` | `external_agents::FilesDecl` | Move it into `permissions/external_files.rs`. `external_agents.rs` re-exports it. | 2f |
| 7 | mcp → store | `mcp/add.rs:13` | `write_atomic` | Use `muon_io::fs::write_atomic`. | 3, 4d |
| 8 | provider, chamber → net, http_guard | `provider/http.rs:17-18`, `chamber/sso/*`, `chamber/host/sso.rs` | — | `muon-io` | 3 |
| 9 | loop → `Inner`, `Agent`, prefs, tasks | `runner.rs:300-470`, `compaction/mod.rs`, `compaction/summary.rs`, `step_stream.rs` | — | Add the `LoopAgent` trait and a `LoopSettings` snapshot (§3, Step 5a). | 5a |
| 10 | compaction ↔ turns::local | `compaction/mod.rs:39` (`KEEP_FROM`), `turns/local.rs:394` (`compaction::compacted`) | — | Move `KEEP_FROM`, `append_step`, `is_marker` and `append_block` into a new `engine/turns/host.rs`, together with `TurnHost`. | 5a |
| 11 | compaction → engine tasks | `compaction/mod.rs:38,249` | `tasks::render::for_model` | Move `for_model` and its tests into `engine/task_list.rs`. | 5a |
| 12 | turn wire types needed below the engine | `engine/turns/mod.rs` | `TurnContext`, `ToolCallRequest`, `ToolCallResult`, `Step`, `StreamDelta`, `TurnEnd`, `TurnOffer`, `TurnClaim`, `TurnCommand`, `LeaseId` | Move them to `muon_protocol::turn`. `turns/mod.rs` re-exports them. | 1b |
| 13 | chamber → runners wire | `chamber/client.rs:42,45`, `chamber/wire.rs:17` | `Command`, `Frame`, `Hello`, `PROTOCOL`, `auth::Identity` | Move `runners/wire.rs` and `Identity` (with its `impl`) to `muon_protocol::runner`. `runners/mod.rs` uses `pub use muon_protocol::runner as wire;`. | 6a |
| 14 | chamber → runners transport and shared | `chamber/client.rs:43-44` | `Transport`, `LinkError`, `Subscription`, `SharedTransport`, `Connector`, `PinnedHost`, `Waiting`, `Admission`, `OpenUrl` | Move them to a new `chamber/link.rs`. `runners/transport.rs` and `runners/shared.rs` re-export them. | 6a |
| 15 | chamber → store | `keys.rs:16,132`, `members.rs:31`, `audit.rs:18` | `KeyPair::load_or_create(&Store)`, `write_atomic`, `OWNER_ONLY` | `load_or_create` becomes a free function in core `chamber/stored_keys.rs`; the orphan rule forbids an inherent `impl` there. The file helpers come from `muon_io::fs`. | 6a |
| 16 | chamber → preferences | `relay/mod.rs:16,59`, `sso/config.rs:14,120` | `relay::configured`, `SsoConfig::configured` | Move both into core `chamber/configured.rs` as `relays(data)` and `sso(data)`. | 6a |
| 17 | chamber → avatar | `frame.rs:34`, `client.rs:741,863,1159` | `avatar::MAX_BYTES`, `avatar::is_hash` | Move them to `chamber/picture.rs`. `avatar.rs` re-exports them. | 6a |
| 18 | chamber → build_info | `client.rs:57-58` | `software()` | Pass the string in: `ChamberConnector::new(device, software)` and a `Target.software` field. Core adds `build_info::software()`. | 6a |
| 19 | chamber (host side) → engine, runners | `host.rs`, `host/*`, `redact.rs`, `sso/picture.rs` | — | They stay in core. Move `sso/picture.rs` to `chamber/host/sso_picture.rs`; its only user is `host/avatars.rs:133`. | 6a |
| 20 | extensions → preferences | `validate.rs:810,818`, `effective.rs:21,199-372` | `is_core_key`, `check`, `Prefs`, `keys::WRITING_STYLE` | `is_core_key` is passed in (`is_core_setting: fn(&str) -> bool`). `check` and `describe` move to `muon_extensions::settings`. `build` takes a `&Map<String, Value>` and `writing_style: &str`. | 7a |
| 21 | extensions → prompt | `effective.rs:22,63-67` | `prompt::Role` | Change to `instructions(role: Option<InstructionRole>)`. Core adds `Role::instruction_role()`. | 7a |
| 22 | effective → registry | `effective.rs:12` | `registry::Extension` | Split `Extension` and its `impl` into `extensions/extension.rs`. | 7a |
| 23 | extensions → layout | `validate.rs:996` | `layout::problems` | Move `layout.rs` into `muon-extensions`. Core aliases it. | 7b |

### Not cycles

These items you listed are leaf utilities and move into the harness unchanged: `Roots` (already in `tools/mod.rs`), `processes`, `assets`, `skills`, `pending`, `child_env` and `image_fit`.

### What the loop reaches today besides `TurnHost`

- Settings, read from disk on every call (`Inner::prefs()` loads settings.json): `CACHE_DURATION`, `SMART_COMPACTION`, `COMPACT_AT_TOKENS`, `SMART_MODELS`.
- The task list.
- The read ledger.
- The emitter.
- Provider limits.

`Store` and `git` are reached only from the thread-turn lifecycle (`finish_turn`, `commit_leftovers`), which stays in core.

---

## 2. What goes in each crate

### `crates/muon-protocol`

| From | To |
|---|---|
| `muon-core/src/protocol.rs` | `src/protocol.rs`. **Byte-identical**: keep the name so the fingerprint, `declaration_order` and the docs stay valid. |
| `muon-core/build/protocol_fingerprint.rs`, `.fixture.json` | `build/` |
| `muon-core/tests/protocol_ts.rs`, `protocol_fixtures.rs` | `tests/` |
| fingerprint half of `muon-core/build.rs` | `build.rs` (no git access: see risk 9) |
| the 3 fingerprint tests in `build_info.rs` | `src/lib.rs`, under `#[cfg(test)]` |
| `engine/turns/mod.rs` wire types (1b) | `src/turn.rs` |
| `runners/wire.rs` and `auth::Identity` (6a) | `src/runner.rs` |

`src/lib.rs`:

```rust
mod protocol;            // what the engine and the UI say to each other; ts-rs → protocol.generated.ts
pub use protocol::*;
pub mod turn;            // a turn's commands between Muons (protocol §12.6); not in the UI
pub mod runner;          // the runner protocol (docs/remote-runners.md §5); not in the UI
/// The protocol fingerprint (`build/protocol_fingerprint.rs`).
pub const FINGERPRINT: &str = env!("MUON_PROTOCOL_FINGERPRINT");
```

- Inside this crate, `crate::protocol::X` still resolves because the private module is named `protocol`. So `turn.rs` and `runner.rs` keep their `use crate::protocol::{…}` lines.
- Never put `turn.rs` or `runner.rs` under `src/protocol/`: that folder is part of the fingerprint.

### `crates/muon-io`

- `net.rs`: `RetryPolicy`, `Failure`, `Wait`, `Retries`, `is_retryable_status`, `is_offline`, `describe`, `wait`.
- `http_guard.rs`: `same_origin_redirects`, `builder`, `public_builder`, `check_public_url`, `is_plain_http_off_loopback`, `is_loopback_url`, `is_public`, `read_capped`, `too_large`, `loggable`.
- `fs.rs`: `write_atomic`, `write_synced` (private) and `OWNER_ONLY`, taken from `store.rs:639-680`.
- Everything that is `pub(crate)` today becomes `pub`.

### `crates/muon-harness`

| Sub-step | From `muon-core/src` | To `src/` |
|---|---|---|
| 4a | `child_env.rs`, `pending.rs`, `image_fit.rs`, `processes/` | same names |
| 4b | `tools/` (with `tools/outline/fixtures/`), `assets.rs`, `attachments.rs`, `skills.rs` | same |
| 4c | `provider/` | same |
| 4d | `mcp/`, `hooks/`, `permissions.rs`, `permissions/` | same |
| 5b | `engine/agent_loop.rs` (the loop half of `runner.rs`), `engine/compaction/`, `engine/routing/`, `engine/step_stream.rs`, `engine/task_list.rs`, `engine/turns/host.rs` | `agent_loop.rs`, `compaction/`, `routing/`, `step_stream.rs` (private), `task_list.rs`, `turns.rs` |

Final `src/lib.rs`:

```rust
//! Muon's agent harness, with no UI, store or git. Give `run_loop` a model registry (through
//! the `LoopAgent`), a `TurnHost` (context, tool calls, recorded steps) and a `LoopAgent`
//! (options, settings, where news goes), and it runs a turn. The tools, permissions, MCP and
//! hooks a host answers tool calls with live here too; muon-core is one such host.
use muon_io::{http_guard, net};
use muon_protocol as protocol;

mod agent_loop;
pub mod assets; pub mod attachments; pub mod child_env; pub mod compaction; pub mod hooks;
pub mod image_fit; pub mod mcp; pub mod pending; pub mod permissions; pub mod processes;
pub mod provider; pub mod routing; pub mod skills; mod step_stream; pub mod task_list;
pub mod tools; pub mod turns;

pub use agent_loop::{LoopAgent, LoopError, LoopSettings, run_loop};
pub use turns::TurnHost;
```

Public API:

- **Loop:** `run_loop`, `LoopAgent`, `LoopSettings`, `LoopError`.
- **`turns`:** `TurnHost`, `append_step`, `KEEP_FROM`, and `pub use muon_protocol::turn::*`.
- **`compaction`:** `ContextState`, `compacted`, `SYSTEM`.
- **`routing`:** `Router`, `TierRequest`, `wanted_tier`, `heuristics::auto_tier`.
- **`task_list`:** `for_model`.
- **`provider`:** `Provider`, `ModelRequest`, `ModelResponse`, `StreamEvent`, `ServerToolEvent`, `StopReason`, `ProviderError`, `ListedModel`, `Registry`, `Sources`, `ContributedProvider`, `Tier`, `ModelProfile`, `ProfilePick`, `ModelDef`, `RejectedBlock`, `ServerToolRequest`, `WEB_FETCH`, `WEB_SEARCH`, `SERVER_TOOL_NAMES`, `parse_definition`, `PROVIDER_TEMPLATE`, `SUMMARY_TEMPLATE`.
  - History helpers: `visible_start`, `cleared_ids`, `cleared_outputs`, `client_compaction`, `CLEARED_BLOCK`.
  - `Registry::with_provider`, now public: embedders register their own `Provider`.
- **`tools`:** `Tool`, `ToolSet`, `ToolContext`, `ToolOutput`, `Access`, `CallView`, `Roots`, `ModelImage`, `ReadLedger`, `definition`, `parse_input`, `confine_path`, `display_path`, `truncate_middle`, `search_contents`, `shell_env`.
- **Everything else:** `permissions::{evaluate, ProjectRules, Rule, Subject, Verdict, PermissionBroker, FilesDecl, …}`, `mcp::{McpManager, ServerSpec, ServerOrigin, ServerTransport, McpServerDecl, project_file, secrets, add}`, `hooks::{Hooks, HookSpec, HookAction, HookOrigin, FailClosed, claude_matcher, project_file, scripts}`, `skills::{Skill, SkillRoot, discover, parse_skill_md}`, `processes::*`, `pending::Pending`.
- **Hidden from the docs** (`#[doc(hidden)] pub`, needed only by core): `provider::sse` (used by `engine/external/a2a.rs:23`) and `child_env::note_key_vars`.

### `crates/muon-chamber`

- **Moves:**
  - `chamber/mod.rs` becomes `lib.rs`.
  - Top-level files: `audit.rs`, `client.rs`, `frame.rs`, `invites.rs`, `keys.rs` (without `load_or_create`), `limits.rs`, `members.rs`, `noise.rs`, `presence.rs`, `server.rs`, `session.rs`, `wire.rs`.
  - `relay/mod.rs` (without `configured`) and `relay/host.rs`.
  - `sso/{mod, browser, check, config (without configured), fake_issuer, provider, rules, tokens, verify}.rs`.
  - New in 6a: `link.rs` and `picture.rs`.
- **Stays in core under `chamber/`:**
  - `mod.rs` (the facade), `host.rs`, `host/{avatars, membership, presence, shared, sso, visibility}.rs`, `redact.rs`.
  - New in 6a: `host/sso_picture.rs`, `configured.rs`, `stored_keys.rs`.
- **Public API:** the modules above plus the root types (`PublicKey`, `Member`, `Directory`, `ChamberError`, `HostId`, `Roster`, `RosterChange`) and the protocol id re-exports.

### `crates/muon-extensions`

- **Moves:**
  - `extensions/mod.rs` becomes `lib.rs` (`CODE_PERMISSIONS`, the `*_PREFIX` constants, `MAX_REDIRECTS`, `asset_url`, `ExtensionAsset`).
  - `capabilities`, `claude_plugin`, `contributions`, `editor_themes`, `effective`, `external_agents`, `install`, `manifest`, `runner_profiles`, `sharing`, `state`, `subst`, `user_mcp`, `validate`, `watch`.
  - New in 7a: `extension.rs` and `settings.rs`.
  - Core's `layout.rs`.
- **Stays in core under `extensions/`:** `mod.rs` (the facade), `registry.rs` (`Registry`), `marketplace/`, `migration.rs`, `summary.rs`.

### `crates/muon-core`

- **Keeps:**
  - `engine/` (minus the loop pieces), including `runner.rs`. After 5b it holds only the thread-turn lifecycle (`run_thread_turn`, `retry_thread_turn`, `complete_turn`, `finish_turn`, `commit_leftovers`, `run_turn_with`) and a `run_loop` wrapper.
  - `turns/{local, engine, serve, remote, lease, offer, provider_state, schema, loopback}`.
  - `store*`, `git*`, `runners/` (minus `wire` and the transport traits), the Chamber host glue, `preferences.rs`, `managed.rs`, `memory.rs`, `prompt.rs`, `history.rs`, `dock.rs`, `avatar.rs`, `profile.rs`, `build_info.rs`, `runtimes/`.
- **Public API is unchanged:** `Engine`, `EventSink`, `NewMessage`, `NewThread`, `ExtensionAsset`, `Envelope`, `Store`, `turns`, `protocol`, `avatar`, `build_info`, `chamber`, `dock`, `profile`, `runners`.

---

## 3. Steps

Each step lists what moves, the edits, the path changes, the Cargo changes, the tests that move, and any checks beyond the gate.

### Step 0: Baseline (about 1 h)

1. Confirm the other agents are done and `git status` is clean. Create a branch if commits are wanted.
2. Run `pnpm install && pnpm build`. src-tauri embeds `dist/`, so it needs the built UI even to type-check.
3. Re-run the measurements:
   ```sh
   cd crates/muon-core/src
   for m in provider tools mcp hooks permissions extensions chamber runners; do
     echo "$m: $(grep -rlE "crate::$m\b" engine | wc -l)"
   done
   ```
4. Re-run the reverse-edge grep from Step 2 and expect exactly the 7 edges listed there. A new edge gets a new Step 2 sub-step.
5. Run the gate and record:
   - the test count, in total and per first path segment;
   - `shasum -a 256` of the snapshot file;
   - the fingerprint line in `target/split/debug/build/muon-core-*/output` (`MUON_PROTOCOL_FINGERPRINT=…`);
   - `cargo build -p muon-core --timings`;
   - `touch crates/muon-core/src/engine/runner.rs && time cargo test -p muon-core --no-run`;
   - `du -sh target/split`.

### Step 1a: `muon-protocol` (about 3 h)

**Moves.** `git mv` the files in the §2 protocol table. Don't edit `protocol.rs`.

**Edits:**
1. Create `Cargo.toml`, `build.rs` and `src/lib.rs` (shown above).
   - `build.rs` is core's `build.rs` minus the git and version code.
   - It prints `rerun-if-changed` for `build/protocol_fingerprint.rs`, `src/protocol.rs` and, if it exists, `src/protocol`.
2. Core `build.rs`: keep only `MUON_BUILD_VERSION`.
3. `build_info.rs`:
   - Set `pub const PROTOCOL: &str = muon_protocol::FINGERPRINT;`.
   - Delete its `#[path]` module and its tests; they moved into `muon-protocol/src/lib.rs` with `#[path = "../build/protocol_fingerprint.rs"]` and `include_str!("../build/protocol_fingerprint.fixture.json")`.
4. Core `lib.rs`: replace `pub mod protocol;` with `pub use muon_protocol as protocol;`.
5. Both test files:
   - `use muon_core::protocol::*` becomes `use muon_protocol::*`.
   - In the generated-header strings and doc comments, `crates/muon-core/...` becomes `crates/muon-protocol/...`.
6. `package.json`: `gen:protocol` uses `cargo test -p muon-protocol --test protocol_ts --test protocol_fixtures`.
7. Vite paths:
   - `vite.config.ts:16`: `./crates/muon-protocol/src`.
   - `vite/protocol-fingerprint.test.ts:6,8,26` and the comments in `vite/protocol-fingerprint.ts:1,9`.
   - The comments in `src/lib/protocol.ts:2` and `src/lib/protocol.fixtures.test.ts:2-3`.
8. Run `pnpm gen:protocol`. Only the header lines of `protocol.generated.ts` and of the 4 fixture modules may change. The `// Source hash:` line must not.

**Cargo:**
- Workspace `members` gains `"crates/muon-protocol"`.
- Add `[workspace.dependencies]` holding every dependency muon-core declares, **verbatim**: same version, `features`, `default-features` and comments. That includes `serde_json` with `preserve_order`.
- muon-core and the new crates say `foo.workspace = true`; dev-dependencies add features such as `tokio` `test-util` on top.
- muon-protocol depends on `serde`, `serde_json` and `ts-rs`, with build- and dev-dependency `sha2`.
- muon-core drops `ts-rs` and `[build-dependencies] sha2`, and adds `muon-protocol`.
- `Cargo.lock` may only gain the new package.

**Paths:** none change in core or downstream.

**Tests moving:** `protocol.rs` (1), `protocol_ts`, `protocol_fixtures`, and 3 fingerprint tests.

**Check:**
- The fingerprint in `target/split/debug/build/muon-protocol-*/output` equals the Step 0 value.
- `pnpm exec tsc --noEmit && pnpm test` passes.

### Step 1b: turn wire types (about 1 h)

- Cut `LeaseId`, `TurnContext`, `ToolCallRequest`, `ToolCallResult`, `Step`, `StreamDelta`, `TurnEnd`, `TurnOffer`, `TurnClaim` and `TurnCommand` out of `engine/turns/mod.rs`. Move them, with the test `turn_commands_have_the_wire_shape_of_the_protocol`, into `muon-protocol/src/turn.rs`.
- In `engine/turns/mod.rs`, add `pub use crate::protocol::turn::{…};` with an explicit list.
- `TurnHost`, `TurnLink` and the `PauseReason`/`TurnOfferReason` re-exports stay where they are.
- **Paths:** unchanged everywhere.

### Step 2: Cut the harness's edges into extensions (about 2 h, one commit per sub-step; can run in parallel with Step 1)

| Sub-step | Edge (from §1) |
|---|---|
| 2a | 1: rename `ExtensionProvider` to `provider::ContributedProvider`. Touches 5 files: `provider/registry.rs`, `extensions/effective.rs`, `extensions/mod.rs`, `engine/providers.rs`, and the registry test helper. |
| 2b | 2 |
| 2c | 3 |
| 2d | 4 (its tests in `claude_plugin.rs` move along) |
| 2e | 5 |
| 2f | 6 |

**Check:** this grep must print only `mcp/add.rs:13 crate::store::write_atomic`:

```sh
cd crates/muon-core/src
grep -rnE 'crate::(extensions|store|engine|chamber|runners|preferences|prompt)\b' \
  provider tools mcp hooks permissions processes \
  permissions.rs skills.rs assets.rs attachments.rs image_fit.rs child_env.rs pending.rs
```

### Step 3: `muon-io` (about 1.5 h)

- **Moves:** `git mv` `net.rs` and `http_guard.rs`, and cut `write_atomic`, `write_synced` and `OWNER_ONLY` (with any tests of them) into `fs.rs`.
- **Core:**
  - `lib.rs`: replace `mod net; mod http_guard;` with `use muon_io::{http_guard, net};`.
  - `store.rs`: `pub(crate) use muon_io::fs::{OWNER_ONLY, write_atomic};`, so the 10 core users keep `crate::store::…`.
- **Cargo:** new member; core depends on it.
- **Tests moving:** `net` (9) and `http_guard` (7).

### Step 4: `muon-harness`, in four moves

Shared mechanics for every sub-step:

1. `git mv` the files.
2. Replace `mod x;` in core `lib.rs` with an entry in one `use muon_harness::{…};` line.
3. Fix visibility by following the compiler:
   - If an embedder could use the item, make it `pub` with a doc comment.
   - If only core needs it, make it `#[doc(hidden)] pub`.
   - Test-only items go behind `#[cfg(any(test, feature = "testing"))]`.
   - Never make a whole module `pub` to reach one item; re-export the item instead.
4. Before moving a module, list its test helpers that core uses:
   ```sh
   grep -rnE 'crate::<module>::(tests|testing|fake_api|fixture)' crates/muon-core/src
   ```
5. **Never widen `cfg(test)` on a `mod tests`.** Its imports turn into unused-import errors under `testing`. Move the helper into a `testing` module first.

Harness `Cargo.toml` features:

```toml
[features]
# Helpers muon-core's tests share: fake model API, bundled-provider registry, the MCP fixture server.
testing = ["dep:tempfile", "rmcp/server", "rmcp/transport-io"]   # the rmcp features arrive in 4d
```

Core gets `[dev-dependencies] muon-harness = { path = "../muon-harness", features = ["testing"] }`.

**4a: leaves (about 2 h).**
- Moves: `child_env.rs`, `pending.rs`, `image_fit.rs`, `processes/`.
- Make `pub`: the `child_env` functions, `image_fit::reader`, and 3 items in `processes`.
- Move `image_fit::tests::sample` into `image_fit::testing::sample`. Update its 4 users: `avatar.rs`, `profile.rs`, `engine/e2e/api_errors.rs:16` and `engine/e2e/avatars.rs:26`.
- Tests moving: 45.

**4b: tools (about 3 h).**
- Moves: `tools/`, `assets.rs`, `attachments.rs`, `skills.rs`.
- `ToolContext::in_dir` (`tools/mod.rs:154`) gets `cfg(any(test, feature = "testing"))`; until 4d, core's `mcp` tests still use it.
- Make `pub` the items core uses: `ReadLedger`, `capped_output`, `protected`, `resolve_symlinks`, `Attached`, `attach`, `image_media_type`, `sanitize`, `save`.
- Tests moving: 83.

**4c: provider (about 3 h).**
- Moves: `provider/`. The harness `lib.rs` gains `use muon_io::{http_guard, net};`.
- Behind `testing`: `fake_api` (`provider/mod.rs:18`), `registry::testing` (`registry.rs:544`), and the `for_anthropic`/`assemble_anthropic` re-exports (`mod.rs:33`).
- Make `Registry::with_provider` (`registry.rs:143`) always `pub`.
- Make `pub`: `CLEARED_BLOCK`, `cleared_ids`, `cleared_outputs`, `client_compaction`, `visible_start`, `SUMMARY_TEMPLATE`, `Registry::model_def`, and `pub use definition::ModelDef`. `sse` becomes `#[doc(hidden)] pub`.
- `definition.rs:647` still resolves `../../src-tauri/...`, because every crate sits at the same depth.
- Tests moving: 118.

**4d: mcp, hooks, permissions (about 3 h).**
- Moves: `mcp/`, `hooks/`, `permissions.rs`, `permissions/`.
- `mcp/add.rs:13` changes to `use muon_io::fs::write_atomic;`.
- **The MCP fixture runs the current test binary with the filter `mcp::fixture::serve_when_asked`** (`mcp/fixture.rs:49-50`), and `engine/e2e/mcp.rs:125` asserts that string. Handle it like this:
  - In the harness, gate `mod fixture` with `any(test, feature = "testing")`.
  - Move the test body into `pub fn serve_if_asked()`, and keep `#[cfg(test)] #[test] fn serve_when_asked() { serve_if_asked() }`.
  - In core, turn `mod mcp;` into a facade file `src/mcp.rs`, so core's test binary has the same test path:

    ```rust
    pub use muon_harness::mcp::*;
    #[cfg(test)]
    pub(crate) mod fixture {               // shadows the glob's `fixture`
        pub(crate) use muon_harness::mcp::fixture::*;
        /// Core's test binary serves the fixture too when it runs itself as one.
        #[test]
        fn serve_when_asked() { muon_harness::mcp::fixture::serve_if_asked() }
    }
    ```
- Core drops `rmcp` from its dependencies and dev-dependencies; nothing outside `mcp/` uses it.
- Tests moving: 74.
- **Check:** `cargo test -p muon-core mcp` passes, which proves the self-exec works.

### Step 5: The loop

**5a: the `LoopAgent` seam inside core (about 5 h; the only step that rewrites logic).**

Create `engine/agent_loop.rs` from `runner.rs`: `LoopError` (with `From<ProviderError>` and `reason`), `TurnHistory`, `run_loop`, `drive` and `send_call`. Add this trait:

```rust
/// What the loop needs from the agent it runs. The project side (context, tool calls,
/// recorded steps) is the `TurnHost`'s.
pub trait LoopAgent: Send + Sync {
    /// The prompt cache key, and for logs.
    fn id(&self) -> &str;
    /// Read at every step, so a model change applies at the next one.
    fn options(&self) -> AgentOptions;
    fn providers(&self) -> Arc<Registry>;
    /// The settings the loop reads, as they are now.
    fn settings(&self) -> LoopSettings;
    fn server_tools(&self) -> Vec<ServerToolRequest>;
    /// How full its context is, kept across turns.
    fn context(&self) -> &Mutex<ContextState>;
    /// Compaction keeps the task list whole.
    fn tasks(&self) -> Vec<Task>;
    /// The model no longer sees what it read.
    fn forget_reads(&self);
    fn set_status(&self, status: AgentStatus, activity: Option<String>);
    fn emit(&self, event: AgentEvent);
    fn server_tool(&self, event: ServerToolEvent);
    fn provider_replied(&self, provider: &str, rate_limits: &[RateLimit]);
}

pub struct LoopSettings {
    pub cache_duration: String,
    pub compact_at_tokens: u64,
    pub smart_compaction: bool,
    pub smart_models: bool,
}

pub async fn run_loop(agent: &dyn LoopAgent, host: &dyn TurnHost, cancel: &CancellationToken)
    -> Result<(), LoopError>;
```

Replace each access one for one. **Don't reorder calls or hoist them:**

| Today | With the seam |
|---|---|
| `agent.set_status(&inner.emitter, s, a)` | `agent.set_status(s, a)` |
| `agent.emit(&inner.emitter, e)` | `agent.emit(e)` |
| `inner.providers()` | `agent.providers()` |
| `inner.prefs()` | `agent.settings()`: exactly one call where each `prefs()` call was |
| `agent.info.id` | `agent.id()` |
| `inner.provider_tool_requests(agent)` | `agent.server_tools()` |
| `inner.show_server_tool(agent, ev)` | `agent.server_tool(ev)` |
| `inner.record_rate_limits(p, l)` then `refresh_balances(Some(p))` | `agent.provider_replied(p, l)` (same order inside) |
| `agent.context.lock()` | `agent.context().lock()` |
| `agent.reads.reset()` | `agent.forget_reads()` |
| `inner.tasks.get(&inner.emitter, id)` | `agent.tasks()` |
| `render::for_model` | `task_list::for_model` |

Then:
- Rewrite `step_stream.rs`, `compaction/mod.rs` and `compaction/summary.rs` to take `&dyn LoopAgent`.
- Create `engine/turns/host.rs` with `TurnHost` (from `turns/mod.rs`) and `KEEP_FROM`, `append_step`, `is_marker`, `append_block` (from `turns/local.rs:44,365-405`). `turns/mod.rs` re-exports them.
- Move `compaction::pretend_idle` to `ContextState::pretend_idle`, gated `any(test, feature = "testing")`. Its user is `engine/e2e/compaction.rs:521`.
- Make `compaction::SYSTEM` an ungated `pub`.
- Add `engine/loop_agent.rs`: `struct EngineLoopAgent<'a> { inner: &'a Arc<Inner>, agent: &'a Arc<Agent> }` implementing `LoopAgent`.
- Keep `runner::run_loop(inner, agent, host, cancel)` as a wrapper, so `delegate.rs:204` and `turns/engine.rs:420` don't change.
- Write the moving files using only `super::{agent_loop, compaction, routing, step_stream, task_list, turns}` and `crate::{protocol, provider, tools, image_fit}`. Then 5b is a pure move.

**Check:**
- This grep returns nothing:
  ```sh
  cd crates/muon-core/src
  grep -nE 'Inner|agent::Agent|crate::(engine|preferences|store|git|extensions|chamber|runners)\b' \
    engine/agent_loop.rs engine/step_stream.rs engine/compaction engine/routing \
    engine/turns/host.rs engine/task_list.rs
  ```
- The snapshot test, `engine/e2e/{compaction,api_errors,network_retries,interruptions,interrupt_now,remote_turns}.rs` and `turns/loopback.rs` pass.

**5b: move the loop to the harness (about 4 h).**
- `git mv` the files in the §2 harness table, row 5b.
- `engine/mod.rs` replaces `mod compaction; mod routing; mod step_stream;` with `use muon_harness::{compaction, routing};`.
- `engine/turns/mod.rs` uses `pub use muon_harness::turns::{TurnHost, KEEP_FROM, append_step};`.
- Add `crates/muon-harness/tests/embed.rs`. It must use only the public API, with no `testing` feature:
  - a scripted `Provider`;
  - `Registry::load` with one minimal `ContributedProvider` JSON, then `.with_provider(…)`;
  - an in-memory `TurnHost` that runs `ToolSet::read_only()` tools in a temp directory;
  - a recording `LoopAgent`.
  - Assert: tool_use, then tool_result, then the final text; `Ok(())`; and a `Thinking` status.
  - Add the smallest missing public constructors it needs, for example `ToolContext::new`. This test is the proof the harness can be embedded.
- Tests moving: `routing` (23), `compaction` (20), `task_list` (2-4), plus the new embed test.

### Step 6: `muon-chamber`

**6a: decouple inside core (about 5 h; needs 1b and 3).**
- Rows 13-19 of §1.
- muon-runner changes:
  - `relay::configured(...)` becomes `chamber::configured::relays(...)` at `up.rs:265`, `up.rs:403` and `main.rs:282`.
  - `SsoConfig::configured(...)` becomes `chamber::configured::sso(...)` at `sso.rs:27`.
- Callers of `KeyPair::load_or_create` switch to `chamber::stored_keys::load_or_create`: `chamber/host.rs:181`, `runners/desktop_host.rs:166`, `runners/shared.rs:162`, `e2e/teams.rs:47`, `e2e/chamber.rs:964`. Its test in `keys.rs:405-420` moves along.
- Add `build_info::software()`. Use it in `runners/shared.rs:165`, `runners/host.rs:388` and the e2e relay tests.
- Move the `configured`-only assertions in the `relay` and `sso/config` tests into `configured.rs`.
- **Check:** this grep returns nothing:
  ```sh
  cd crates/muon-core/src
  grep -rnE 'crate::(engine|runners|store|preferences|avatar|profile|build_info)\b' chamber \
    | grep -vE 'chamber/(host|redact|configured|stored_keys)'
  ```

**6b: move (about 3 h).**
- `git mv` the files; `chamber/mod.rs` becomes `lib.rs`.
- In the moved files, run `sed -i '' 's/crate::chamber::/crate::/g'` (45 occurrences).
- The new `lib.rs` gets `use muon_io::{http_guard, net}; use muon_protocol as protocol;`.
- Gate `sso::fake_issuer` behind a `testing` feature. Core's dev-dependency enables it for `e2e/sso.rs` and `e2e/avatars.rs`.
- Core's new `chamber/mod.rs`:
  ```rust
  pub use muon_chamber::*;
  pub mod host;
  pub(crate) mod redact;
  pub mod configured;
  pub mod stored_keys;
  ```
  None of these names exist in `muon_chamber`.
- Move the pinned dependencies with their comments: `snow = "=0.10.0"`, `jsonwebtoken = "=12.0.0"`, `tokio-tungstenite`, `rustls*`, `unicode-normalization`.
- Tests moving: about 85. Core keeps `host/` (3 tests), `redact.rs` (5) and the e2e tests.

### Step 7: `muon-extensions`

**7a: decouple inside core (about 4 h; can start after Step 2).**
- Rows 20-22 of §1.
- Thread `is_core_setting: fn(&str) -> bool` through `validate::load`, `install::{install_archive, install_folder, install_managed}` and `Checker::settings`. Core passes `preferences::is_core_key` at:
  - `extensions/registry.rs:436,682`;
  - `engine/extension_host.rs:837,1009`;
  - `engine/code_hooks.rs:183`;
  - `engine/marketplace.rs:499,542,664,683,694`;
  - `engine/mcp_add/mod.rs:159`;
  - `engine/managed_extensions.rs`;
  - the tests.
- Validate's own tests pass a fake that accepts the key its test uses (`validate.rs:1705`).
- `effective::build(active, settings: &Map<String, Value>, writing_style: &str, secrets, generation)`: core passes `prefs.values()` and `prefs.str(keys::WRITING_STYLE)`.
- **Rejected alternative:** a global `OnceLock` for the core-setting check. It is hidden state, and a forgotten registration silently allows core keys.

**7b: move (about 3 h).**
- `git mv` the files; run `sed 's/crate::extensions::/crate::/g'`.
- The new `lib.rs` gets these aliases:
  ```rust
  use muon_chamber as chamber;
  use muon_harness::{hooks, mcp, permissions, provider, skills};
  use muon_protocol as protocol;
  ```
- Core's new `extensions/mod.rs`:
  ```rust
  pub use muon_extensions::*;
  mod registry;
  pub use registry::Registry;
  pub mod marketplace;
  pub mod migration;
  mod summary;
  ```
- Core `lib.rs`: `use muon_extensions::layout;`.
- `is_server_name` becomes `pub`.
- Tests moving: about 41 plus `layout` (6). Core keeps the registry (14), marketplace (25) and migration (4) tests.

### Step 8: Cleanup, CI guards, docs, measurements (about 3 h)

- Remove the dependencies muon-core no longer uses: delete each one and run `cargo check -p muon-core --all-targets`. Keep "already built for X" comments with whichever crate still owns the dependency.
- Add to `ci.yml` (engine job):
  ```yaml
  # The harness and Chamber stay libraries: neither may come to depend on the engine.
  - run: "! cargo tree -p muon-harness -e normal --prefix none | grep -E '^muon-(core|chamber|extensions) '"
  - run: "! cargo tree -p muon-chamber -e normal --prefix none | grep -E '^muon-(core|harness|extensions) '"
  # Test helpers never reach the app.
  - run: "! cargo tree -p muon -e normal,build,features -i muon-harness | grep testing"
  ```
- Update the docs (§4) and re-run the Step 0 measurements.

---

## 4. Cross-cutting concerns

**ts-rs and `pnpm gen:protocol`**
- After Step 1a, `cargo test -p muon-protocol --test protocol_ts --test protocol_fixtures` generates the TypeScript. It no longer compiles muon-core, so it gets faster.
- The output paths (`src/lib/protocol.generated.ts`, `src/lib/__fixtures__/protocol/`) and CI's `git diff --exit-code` step are unchanged.
- The one-time diff is the header lines.
- The doc line at `protocol.rs:3662` (``muon_core::build_info::PROTOCOL``) stays true because of the re-export. Don't edit it: that would change the fingerprint.

**Feature flags**
- Use only `testing` (harness and chamber). Add no default features.
- Don't feature-gate providers (for example Bedrock/aws) in this split. That is a separate change with its own behavior risk.

**Shared test helpers: use a `testing` feature, not a separate testing crate.**
- The helpers need crate internals: `definition::load_dir`, `Processes::new`, private `ContextState` fields.
- A crate that dev-depends on a crate that depends on it also compiles two copies of the harness types inside the harness's own unit tests.
- The scripted models in `engine/e2e.rs` stay in core: they drive the `Engine` and check `titles::SYSTEM` and similar. The embed test has its own 20-line scripted provider.

**`CARGO_TARGET_DIR` sizes**
- Today `target/` is 160 GB:
  - `debug` 68 GB (39 GB in `deps`, 25 GB in `incremental`; about 49,900 stale `muon_core-*` files);
  - `verify` 47 GB, `memory` 18 GB, `shared-context` 15 GB, `mptest` 12 GB;
  - 551 GB free on the disk.
- Use a fresh `target/split`. Each step that adds a path dependency changes muon-core's hash and leaves a stale copy behind: a test binary of about 110 MB, the rlib and an incremental folder. Expect a few GB per phase.
- Delete `target/split/debug/incremental/muon_core-*` between phases if space is tight, and delete `target/split` when done.
- Steady state:
  - The two protocol test binaries stop linking muon-core.
  - The harness, chamber and extensions crates add one unit-test binary each.
  - The `testing` variant adds one more harness/core build. A `cargo test --workspace` already builds a different dependency set than `cargo build -p muon` today (rmcp server and tokio test-util), so that kind of duplication isn't new.
- Tell the user the other per-task folders (about 92 GB) can go once their tasks are done. Don't delete them yourself.

**Extension SDK**
- It isn't coupled to the Rust crates.
- Update the comment at `src/lib/extension-host-api.ts:44` to `crates/muon-extensions/src/lib.rs`.
- Bundled extensions stay in `src-tauri/resources/extensions`. Tests reach them through `CARGO_MANIFEST_DIR/../../`, which works from every crate.
- No bundled content goes into the harness (extension-first rule): providers arrive as `ContributedProvider` JSON.

**src-tauri:** no import changes, because the facade keeps them. Verify with `cargo build -p muon`.

**muon-runner and muon-relay**
- muon-runner: the 4 lines in Step 6a.
- muon-relay: none. In Step 8, update the comments in its `Cargo.toml:9`, `src/proof.rs:103` and `tests/relay.rs:62` to say muon-chamber.

**Docs to update in Step 8**
- **CLAUDE.md:**
  - Layout: one bullet per crate, as in §2.
  - Commands: `cargo test --workspace`, or `-p muon-core` for engine and e2e tests and `-p muon-harness` for the loop, tools and providers.
  - Wire changes: the paths of `protocol.rs` and `protocol_fixtures.rs`.
  - "Working with several agents": the shared files become `crates/muon-protocol/src/protocol.rs`, `crates/muon-harness/src/agent_loop.rs`, core `engine/runner.rs`, each crate's `lib.rs` and `Cargo.toml`, and the workspace `Cargo.toml`.
  - Add: harness behavior that doesn't need the engine gets a test in the harness.
- **README:** the "Develop" table (`cargo test` line) and the "Architecture" block.
- **`docs/*.md`:** the paths found by `grep -rnoE 'crates/muon-core/[A-Za-z0-9_/.]+' docs`. That covers extensions-design, model-routing, multiplayer/plan, multiplayer/sso, remote-runners, external-agents and scheduled-threads.
- **TypeScript comments** naming moved files: `src/features/project/context-progress.ts:33` (tools) and `src/features/external/mentions.ts`.
- Leave alone: `docs/audit-2026-12-05.md` (historical) and `tools/ui-harness/*` (made-up transcripts).

---

## 5. Risks and how to detect them

| # | Risk | Detection and mitigation |
|---|---|---|
| 1 | The loop behaves differently after 5a (call order, settings read at another moment). | The request snapshot must stay byte-identical; it covers tools, approvals, steering, a subagent and both kinds of compaction. Also run the e2e tests listed in 5a. Follow the one-for-one table and review the diff of `drive` side by side with the old version. |
| 2 | JSON key order changes because a crate built alone lacks `serde_json/preserve_order`. | Copy features verbatim through `[workspace.dependencies]`. Run `cargo test -p <crate>` alone; the snapshot and the protocol fixtures catch reordering. |
| 3 | Tests vanish: a moved file isn't declared with `mod`, or a `cfg` is wrong. | The test count never drops below the baseline. Compare the per-prefix counts. |
| 4 | The MCP fixture self-exec breaks. | `cargo test -p muon-core mcp` and the assertion at `e2e/mcp.rs:125`; the facade in 4d. |
| 5 | `testing` leaks into the app. | The `cargo tree … grep testing` CI guard. |
| 6 | Orphan rule or inherent `impl`s across crates. | Only two exist: `KeyPair::load_or_create` and `SsoConfig::configured`, both turned into free functions. Everything else is a local type implementing a foreign trait, which is allowed: `TurnHost` for `LocalTurnHost`/`RemoteTurnHost`/test hosts, `LoopAgent` for `EngineLoopAgent`, `Provider` for the e2e models, `Transport`/`Connector` for `InProcess`/`Http`/`DeviceConnector`, and `Directory` for `SharedDirectory`. The compiler reports E0116/E0117 immediately. |
| 7 | Too many items become `pub`. | Follow the rules in Step 4: embedder API is `pub`, core-only is `#[doc(hidden)]`, tests use `testing`. Keep clusters together so most items stay `pub(crate)`. At the end of 5b, review `cargo doc -p muon-harness --no-deps`. |
| 8 | Clippy lints that only fire on `pub` items (`new_without_default`, `len_without_is_empty`) fail `-D warnings`. | Clippy in the gate. Add `Default`, or an `#[allow]` with a reason. |
| 9 | A slower build. | muon-protocol's `build.rs` must not read git; otherwise every commit rebuilds the whole workspace. `VERSION` stays in core's `build.rs`. Compare `--timings` and the touch-and-rebuild times with Step 0. Expect faster core edits; a harness edit rebuilds harness, core and the shell. Release uses fat LTO, so runtime is unaffected. |
| 10 | serde and ts-rs derive paths. | Only `protocol.rs` derives `TS`, so only muon-protocol needs ts-rs. Every crate with `Serialize`/`Deserialize` lists `serde` directly. `deserialize_with = "one_or_many"` (`provider/profile.rs`) is a local function and moves with its type. |
| 11 | The fingerprint drifts and the UI sees a "stale engine". | Compare the build-output fingerprint with Step 0; the vitest fingerprint test; the gen diff. |
| 12 | Global state gets duplicated (`child_env::PROVIDER_FILE_VARS`, the `image_fit` cache). | `git status` must show renames (R), not adds. Search with `grep -rn 'fn write_atomic\|static PROVIDER_FILE_VARS' crates/`: each name appears once. |
| 13 | Log targets change (`muon_core::provider` becomes `muon_harness::provider`). | Harmless with the default `"info"` filter; mention it in the PR. |
| 14 | Conflicts with other agents. | Work on a quiet tree with small rename-only commits. If someone edits a moved file, re-apply the change at the new path. |

---

## 6. Estimates and order

| Step | Estimate | Needs |
|---|---|---|
| 0 Baseline | 1 h | — |
| 1a Protocol crate | 3 h | 0 |
| 1b Turn wire types | 1 h | 1a |
| 2a-f Cut edges into extensions | 2 h | 0 |
| 3 muon-io | 1.5 h | 1a |
| 4a Leaves | 2 h | 2, 3 |
| 4b Tools | 3 h | 4a |
| 4c Provider | 3 h | 4b |
| 4d MCP, hooks, permissions | 3 h | 4c |
| 5a `LoopAgent` in place | 5 h | 1b |
| 5b Loop to harness + embed test | 4 h | 4d, 5a |
| 6a Chamber decoupling | 5 h | 1b, 3 |
| 6b Chamber move | 3 h | 6a |
| 7a Extensions decoupling | 4 h | 2 |
| 7b Extensions move | 3 h | 4d, 6b, 7a |
| 8 Cleanup and docs | 3 h | all |

That is about 46 focused hours, roughly 6 working days for one agent. Scale it by the build times measured in Step 0.

**Strictly in order:** 1a → 1b; 3 → 4a → 4b → 4c → 4d → 5b; 6a → 6b → 7b; 8 last.

**Can run in parallel** (different files; serialize the small edits to the workspace `Cargo.toml`, `Cargo.lock`, core `Cargo.toml` and core `lib.rs`):
- 2 with 1;
- 5a with 3-4: it touches `runner.rs`, `compaction/`, `step_stream.rs`, `turns/{mod,local}.rs`, `tasks/` and `agent.rs`;
- 6a with 4-5;
- 7a with 3-6.

For a single agent, follow the table order. If you want the riskiest behavior work first, 5a may move up to right after 1b.

---

### Critical files for implementation
- `/Users/tobischw/muon/crates/muon-core/src/lib.rs`
- `/Users/tobischw/muon/crates/muon-core/src/engine/runner.rs`
- `/Users/tobischw/muon/crates/muon-core/src/engine/compaction/mod.rs`
- `/Users/tobischw/muon/crates/muon-core/src/engine/turns/mod.rs`
- `/Users/tobischw/muon/crates/muon-core/Cargo.toml`

---

## As built

The crate graph is as planned; muon-extensions needs no muon-io. Where the build differed:

- **1a.** Core had an inherent `impl` on a protocol type that Risk 6 missed: `MarketplaceRating::score` and `is_valid` (`extensions/marketplace/index.rs`). They became the free functions `rating_score` and `is_valid_rating`. Core's `build.rs` prints `rerun-if-changed=build.rs`, so a build without `.git` doesn't rerun it on every change.
- **2d, 5a, 6a.** Three tests were split where their subjects moved apart (the Claude matcher, `for_model` and `relay::configured`), so the count grew from 1256 to 1261, with the embed test and the harness's own MCP fixture test.
- **3.** `RetryPolicy::STANDARD` had a `cfg(test)` variant with millisecond waits, and `cfg(test)` never reaches a dependency. muon-io has a `testing` feature for it, turned on by the dev-dependencies of core and the harness. `cargo test -p muon-harness` alone found the harness's missing one (it waited real seconds), which a workspace run hid.
- **4b–4d.** `tools::protected` and `resolve_symlinks` were hidden-public for two steps, until permissions joined the harness. The harness's test helpers that core uses (`fake_api`, `registry::testing`, `for_anthropic`, `assemble`, `repo_builtins_dir`) are `pub` behind `testing`.
- **5a.** `turns` also exports `is_marker` (`LocalTurnHost` records steps with it), and `task_list` also exports `progress` and `wire_name` (core's task renderer uses them). `compaction::SYSTEM` stayed test-only until 5b, since a `pub use` nothing reads is a warning inside core.
- **5b.** The embed test needed no new constructor: `ToolContext`'s fields are public. Eight doc links to private items were fixed now that the harness's docs are public.
- **6a.** muon-runner also called `KeyPair::load_or_create` twice (`main.rs`); both use `stored_keys::load_or_create`. Chamber's own client tests call their devices `Muon test`, since the build version is core's.
- **7a.** muon-extensions' tests pass their own `is_core_setting`: validate's knows `agent.defaultMode`, and the install, sharing and contributions tests' knows none.
- **7b.** Core's registry, marketplace and summary reach into `contributions`, `effective`, `validate`, `state`, `sharing` and `runner_profiles`, so those modules are public; so is `external_agents::host`.
- **8.** Core dropped 13 dependencies (the AWS crates, `jsonwebtoken`, `notify`, `rustls*`, `snow`, `tokio-rustls`, `tokio-tungstenite`, `unicode-normalization`). CI also checks that muon-chamber's and muon-io's `testing` features never reach the app.
- **Flaky tests.** Several e2e tests (`team_directory`, `terminals`, `context_refresh`, the Chamber rate limit, the task reminders) time out under machine load in some runs. Each passed in the other run of the same gate or when rerun. `team_directory` also fails 2 times in 10 at the baseline commit.
