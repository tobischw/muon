<p align="center">
  <img src="src-tauri/icons/icon.png" alt="Muon icon" width="112" height="112" />
</p>

<h1 align="center">Muon</h1>

<p align="center">
  <strong>Run many agents. Follow every one.</strong><br />
  A desktop app for coding agents. Each task gets its own thread, git branch, and subagents.
</p>

<p align="center">
  <a href="#how-it-works">How it works</a> &middot; <a href="#get-started">Get started</a> &middot; <a href="#architecture">Architecture</a> &middot; <a href="#docs">Docs</a>
</p>

## How it works

Most AI tools put all your work in one long chat. Muon gives each task a separate thread with its own branch, subagents, and event log.

| Feature | How it works |
| :--- | :--- |
| **Threads** | Start a thread for each task. Threads run side by side with separate context. |
| **Subagents** | Agents split work across parallel subagents, each with its own transcript, status, and cost. |
| **Git worktrees** | Each thread works on a `muon/*` branch under `~/.muon/worktrees/`. Your checkout stays untouched. |
| **Checkpoints and forks** | Every turn saves a checkpoint commit. Fork from any turn to test another approach. |
| **Permissions** | Choose Ask, Auto-edit, or Auto-allow. Reads never ask, and approved rules save per project. |
| **Models and MCP** | Anthropic, OpenAI, Gemini, OpenRouter, and Bedrock are built in. Add local models or MCP servers in Settings; tokens stay in `~/.muon/config.json`. |
| **Local and remote runners** | Run threads on this machine or on a remote `muon-runner` host from the same window. |

### Built for the whole workday

- **Task lists and mid-run steering:** Watch and edit an agent's live plan, or send guidance while it works.
- **Questions, widgets, and screenshots:** Answer multiple-choice prompts, use live forms and previews, and let agents inspect screenshots.
- **Diffs, editor, and processes:** Review git diffs, edit files in Monaco, and watch live output from dev servers.
- **Claude Code compatibility:** `CLAUDE.md`, `AGENTS.md`, `.claude/skills`, and MCP imports from `~/.claude.json` work as they are.
- **Nothing lost on quit:** Every change appends to `events.jsonl`. Reopening Muon restores every thread and resumes interrupted turns.

## Get started

Install Rust, Node.js, pnpm, and the [Tauri v2 prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
pnpm install
pnpm tauri dev
```

Add an API key in **Settings**, or set `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GEMINI_API_KEY`, or `OPENROUTER_API_KEY`. For Amazon Bedrock, use your standard AWS credentials. To add Ollama, LM Studio, or a proxy, read [`docs/providers.md`](docs/providers.md).

### Commands

| Command | Action |
| :--- | :--- |
| `pnpm tauri dev` | Run the desktop app with hot reload. |
| `pnpm dev:steady` | Run the app without hot reload or Rust rebuilds. |
| `pnpm exec tsc --noEmit && pnpm test` | Run TypeScript checks and UI tests. |
| `cargo test --workspace` | Run Rust tests, including scripted end-to-end runs. |
| `cargo clippy --workspace --all-targets` | Run Rust lints across the workspace. |
| `pnpm site:dev` | Run the landing page in `site/` on port `1430`. |
| `pnpm marketplace` | Run the local extension marketplace on port `7338`. |

## Architecture

Muon is a Tauri 2 shell around a Rust engine and a React 19 UI. The engine writes `Envelope` events to `~/.muon/threads/<id>/events.jsonl`, and the UI folds that stream in a pure reducer.

```text
crates/muon-core/   Agent engine without Tauri or UI code.
  protocol.rs       Wire types shared with the UI (mirrored in src/lib/protocol.ts).
  engine/           Agent loop, tools, subagents, tasks, scheduling, and compaction.
  provider/         Model definitions and translators for Anthropic, OpenAI, Gemini, and Bedrock.
  runners/          Unified hub for local and remote runners.
  extensions/       Extension registry, manifests, and marketplace client.
  mcp/, hooks/      MCP client, secrets, and lifecycle hooks.
  git.rs, store.rs  Worktrees, checkpoints, diffs, and ~/.muon storage.
crates/muon-runner/ Standalone host binary for remote runners.
src-tauri/          Thin Tauri shell and bundled first-party extensions.
src/                React 19 UI, pure event reducer, dock panels, and features.
site/               Landing page.
tools/              Brand generators, UI harness, and local marketplace server.
```

## Docs

| Document | Topic |
| :--- | :--- |
| [`docs/providers.md`](docs/providers.md) | Model providers, local models, and proxies |
| [`docs/extensions-design.md`](docs/extensions-design.md) | Extension architecture, manifest, and SDK |
| [`docs/remote-runners.md`](docs/remote-runners.md) | Local and remote runner hub |
| [`docs/scheduled-threads.md`](docs/scheduled-threads.md) | Scheduled threads |
| [`docs/external-agents.md`](docs/external-agents.md) | External agents |
| [`docs/marketplace-protocol.md`](docs/marketplace-protocol.md) | Extension marketplace protocol |
