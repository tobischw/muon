<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="docs/images/hero-light.png" />
    <img alt="Muon — Run many agents. Follow every one." src="docs/images/hero-dark.png" width="100%" />
  </picture>
</p>

<p align="center">
  <a href="https://github.com/tobischw/muon/releases/latest"><b>Download for macOS</b></a> &middot; <a href="#tour">Tour</a> &middot; <a href="#how-it-works">How it works</a> &middot; <a href="#get-started">Get started</a> &middot; <a href="#architecture">Architecture</a> &middot; <a href="#docs">Docs</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/workspace-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="docs/images/workspace-light.png" />
    <img alt="Muon workspace showing parallel threads, nested subagents, live tasks, git changes, and session artifacts" src="docs/images/workspace-dark.png" width="100%" />
  </picture>
</p>

<p align="center">
  <sub>Parallel threads, nested subagents, live task lists, worktree diffs, and session artifacts in one workspace.</sub>
</p>

## How it works

Most AI tools put all your work in one long chat. Muon gives each task a separate thread with its own branch, subagents, and event log.

| Feature | How it works |
| :--- | :--- |
| **Threads** | Start a thread for each task. Threads run side by side with separate context. |
| **Subagents** | Agents split work across parallel subagents, each with its own transcript, status, and cost. |
| **Git worktrees** | Each thread works on a `muon/*` branch under `~/.muon/worktrees/`. Your checkout stays untouched. |
| **Checkpoints and forks** | Every turn saves a checkpoint commit. Fork from any turn to test another approach. |
| **External agents** | Type `@River` to bring your company's own agents into a thread over [A2A](https://a2a-protocol.org/). The agent can also ask them by itself. |
| **Permissions** | Choose Ask, Auto-edit, or Auto-allow. Reads never ask, and approved rules save per project. |
| **Models and MCP** | Anthropic, OpenAI, Gemini, OpenRouter, and Bedrock are built in. Add local models or MCP servers in Settings; tokens stay in `~/.muon/config.json`. |
| **Local and remote runners** | Run threads on this machine or on a remote `muon-runner` host from the same window. |

### Built for the whole workday

- **Task lists and mid-run steering:** Watch and edit an agent's live plan, or send guidance while it works.
- **Questions, widgets, and screenshots:** Answer multiple-choice prompts, use live forms and previews, and let agents inspect screenshots.
- **Diffs, editor, and processes:** Review git diffs, edit files in Monaco, and watch live output from dev servers.
- **Claude Code compatibility:** `CLAUDE.md`, `AGENTS.md`, `.claude/skills`, and MCP imports from `~/.claude.json` work as they are.
- **Nothing lost on quit:** Every change appends to `events.jsonl`. Reopening Muon restores every thread and resumes interrupted turns.

## Tour

### Worktree diffs and checkpoints

Each thread edits its own `muon/*` worktree branch and saves a checkpoint commit at every turn. Review diffs in Monaco, commit, merge, or fork from any turn.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/diff-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/images/diff-light.png" />
  <img alt="Monaco diff editor open beside an agent transcript and checkpoint divider" src="docs/images/diff-dark.png" width="100%" />
</picture>

### External agents in the thread

Mention an agent that lives outside Muon, such as your company's internal agent, and its reply shows in the thread under its own name. The thread's agent can ask it too. Muon asks you before any file leaves your machine.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/external-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/images/external-light.png" />
  <img alt="A thread where the user mentions River, an external agent, and the thread's agent asks River a follow-up question" src="docs/images/external-dark.png" width="100%" />
</picture>

### Questions, widgets, permissions, and live processes

Answer structured choices, approve commands with reusable project rules, use pinned launch bars, and watch live dev server output beside the thread.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/interactive-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/images/interactive-light.png" />
  <img alt="Waiting thread with pinned dev server widget, multiple-choice question card, permission approval rule, and live process terminal" src="docs/images/interactive-dark.png" width="100%" />
</picture>

### Bring your own models

Anthropic, OpenAI, Gemini, OpenRouter, and Amazon Bedrock are built in. Add Ollama, LM Studio, or any custom proxy as a JSON provider in Settings.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/providers-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/images/providers-light.png" />
  <img alt="Providers settings showing Anthropic, OpenAI, Gemini, OpenRouter, Amazon Bedrock, and local Ollama" src="docs/images/providers-dark.png" width="100%" />
</picture>

### Local and remote runners

Run threads on your machine or on remote `muon-runner` hosts from the same window. Long runs keep going even when your laptop sleeps.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/runners-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/images/runners-light.png" />
  <img alt="Runners settings showing local Mac, connected remote Mac Studio and Linux build box, and unreachable GPU worker" src="docs/images/runners-dark.png" width="100%" />
</picture>

## Get started

[Download the latest release](https://github.com/tobischw/muon/releases/latest) for macOS on Apple Silicon. Open the `.dmg` and drag Muon to Applications.

To build from source, install Rust, Node.js, pnpm, and the [Tauri v2 prerequisites](https://v2.tauri.app/start/prerequisites/).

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
