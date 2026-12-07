# Muon

A desktop harness for coding agents: Tauri 2 + Rust engine + React 19 UI. The README has the overview and layout; `docs/` has the extension design (`extensions-design.md`, read §18 first), the provider format (`providers.md`) and JSON schemas.

## Priorities

1. **Agents first.** Following agents is the product: what each one is doing now, its subagents, and when it's done. Judge every change by whether it makes that clearer.
2. **Clean code.** Small focused modules, names that say what things are, comments that say *why*, no dead code. Delete what a change makes unused.
3. **Quiet UI.** Minimal black and white, Inter, larger type, very little text. Color only for meaning (status, per-agent color). No tinted boxes, glows, left accent bars or "AI-looking" copy; write plainly, without words like "seamless" or "powerful". Dark mode is a lifted black (~#121212), not pure black. The brand layer (app icon, onboarding art in `src/features/brand/`) is dithered purple with sparing green; the rest of the UI stays monochrome.

## Extensions first

If a feature can be a first-party extension, build it as one, and bundle it with the app (`muon.*` ids, enabled by default, can be disabled but not uninstalled). Core is for what extensions can't do: the engine loop, agents, threads, git, permissions, the dock, the extension host itself. Skills, providers, themes, previews, commands, hooks, MCP servers and panels belong in extensions. If a feature needs something the extension API lacks, extend the API rather than putting the feature in core. Bundled extensions ship as app resources (`src-tauri/resources/extensions/<id>/`), never embedded in the binary.

Extension UI should use Muon's design system from the SDK (`_sdk/`: tokens, styles, components) so it looks native. Authors may use anything, but the SDK is the default.

## Layout

- `crates/` holds the engine, split into crates. None has UI or Tauri, and everything is testable without the app.
  - `muon-protocol/`: every wire type. `src/protocol.rs` is what the engine and the UI say to each other; `pnpm gen:protocol` generates its TypeScript (ts-rs) into `src/lib/protocol.generated.ts`, which `src/lib/protocol.ts` re-exports with the few things ts-rs can't carry (id aliases, constants). Never edit the generated file. `turn.rs` and `runner.rs` are the protocols between Muons, which the UI never sees.
  - `muon-io/`: retries, guarded HTTP clients and atomic writes, shared by the crates below.
  - `muon-harness/`: the agent loop as a library with no UI, store or git. `run_loop` runs a turn for a `LoopAgent` against a `TurnHost`. It also holds the model providers (JSON definitions plus translators; history is canonical Anthropic content blocks, other APIs translate), the tools, permissions, MCP, hooks, compaction and routing.
  - `muon-chamber/`: Chamber, the protocol for shared projects: keys, invites, members, sessions, and the client that joins a shared host.
  - `muon-extensions/`: the extension package contract: manifests, validation, installing, and the effective set a project's extensions contribute.
  - `muon-core/`: the engine that composes them, and the facade the app and `muon-runner` use. `engine/` holds the thread-turn lifecycle (`runner.rs`), subagents and the engine-level tools (`ask_user`, `task`, `tasks`, `show_widget`, `collapse_steps`, …); also the extension registry, the Chamber host, `runners/`, `git.rs`, `store.rs` (`~/.muon`) and `preferences.rs` (the settings registry; the settings UI renders from it).
- `src-tauri/` is a thin shell: commands call the engine, and events go to the window. Bundled extensions (built-in providers in `muon.providers`, themes, building defaults, presets, guardrails) live in `src-tauri/resources/extensions/`.
- `src/` is the React UI:
  - `lib/` holds `protocol.ts` (the wire types, generated) and the typed `api.ts` command wrappers.
  - `store/agents.ts` is a pure reducer that folds engine events.
  - `features/*` holds one folder per feature.
  - `components/ui` holds the shadcn components.
- `tools/` has the brand generators (`pnpm brand:icon`) and the mock marketplace.

## How things work

- **Event-sourced.** The engine emits `Envelope { seq, agentId, at, event }` on `muon://event`. These are appended to `~/.muon/threads/<id>/events.jsonl` and replayed on launch. Anything that must survive a restart is an event; keep payloads small (no base64, no streamed output). Engine-wide transient news goes on `muon://engine-event` (`EngineEvent`).
- **One worktree per thread**, on branch `muon/<slug>-<id>`. Checkpoints are commits written from a temp index into `refs/muon/<thread>/<turn>`. Never touch the user's checkout or branches that aren't `muon/`.
- **Model history is append-only** (prompt caching, preserved thinking). Display-only changes, like collapsing steps, never edit messages.
- **Secrets** live only in `~/.muon/config.json` (mode 0600), never in `settings.json`.

## Commands

```sh
pnpm tauri dev                      # run the app (Vite HMR; Rust changes rebuild)
pnpm dev:steady                     # run the app without hot reload or Rust rebuilds; ⌘R / restart to update
pnpm exec tsc --noEmit && pnpm test # UI typecheck + vitest
pnpm build                          # UI production build
cargo test --workspace              # every crate's tests
cargo test -p muon-core             # engine tests, incl. scripted end-to-end runs (engine/e2e.rs)
cargo test -p muon-harness          # the loop, tools and providers, and the embedding test (tests/embed.rs)
pnpm gen:protocol                   # regenerate the TypeScript wire types and fixtures from protocol.rs
cargo clippy --workspace --all-targets
rustfmt --edition 2024 <files>      # format only the files you touched
```

All of these must pass before work counts as done. UI work also needs a look in the running app, or a plain statement that it wasn't checked.

## Conventions

- **Tests:**
  - Engine behaviour gets an e2e test with a scripted model in `engine/e2e.rs`; make no live API calls in tests.
  - Harness behaviour that doesn't need the engine gets a test in the harness. Helpers core's tests share go behind a crate's `testing` feature, never in the app.
  - UI logic lives in pure `.ts` modules with vitest tests next to them. Components stay thin.
- **Fast Refresh:** a `.tsx` file exports components only. Helpers go in a `.ts` file, or every edit triggers a full reload.
- **Wire changes:** a new engine command means a Rust method, a Tauri command (registered in `commands.rs`) and a typed wrapper in `api.ts`. A new agent event means `crates/muon-protocol/src/protocol.rs`, a sample in `crates/muon-protocol/tests/protocol_fixtures.rs`, `pnpm gen:protocol` and the reducer. Mark an `Option` field serde skips when `None` with `#[ts(optional)]`, so TypeScript sees `field?: T` rather than `T | null`.
- **Dock panels** are registered in `features/workspace/panels.ts`, `panels/registry.ts` and `panel-icons.ts`. Reopenable ones are added to `STANDALONE_KINDS`, which feeds ⌘K, the "+" menu and the empty dock. Panels that show an agent carry `agentId`, so they close when it's deleted.
- **Settings** are declared once in `preferences.rs`, never as ad hoc config.
- **New dependencies:** only when needed. Pin versions that are at least two weeks old.

## Working with several agents

Parallel agents are normal here. For agents editing at the same time:
- Each owns a set of files; edit shared files (`crates/muon-protocol/src/protocol.rs`, `crates/muon-harness/src/agent_loop.rs`, core's `engine/runner.rs` and `engine/mod.rs`, each crate's `lib.rs` and `Cargo.toml`, the workspace `Cargo.toml`, `commands.rs`, `api.ts`, `agents.ts`) only with small additive changes, re-reading right before.
- Don't hand-edit `protocol.generated.ts` or the protocol fixtures: change `protocol.rs`, then run `pnpm gen:protocol`. Two agents regenerating produce the same file, so a conflict there resolves by regenerating.
- Keep `cargo build --workspace` green after every step: write a module completely before declaring it with `mod`, and change a signature and its callers together.
- Use a separate `CARGO_TARGET_DIR` (e.g. `target/<task>`) so builds don't queue on cargo's lock.
- Run `rustfmt` on the files you touched, never on module roots or the whole workspace.
