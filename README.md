<p align="center">
  <img alt="" src="src-tauri/icons/128x128@2x.png" width="128" height="128" />
</p>

<h1 align="center">Muon</h1>

<p align="center">
  <b>A development environment where agents write the code, and people follow and work beside them.</b><br />
  Built with Rust, Tauri 2 and React 19. For macOS on Apple silicon.
</p>

<p align="center">
  <a href="https://github.com/tobischw/muon/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/tobischw/muon?style=flat-square&label=release&labelColor=161616&color=2a2a2a" /></a>
  <a href="https://github.com/tobischw/muon/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/tobischw/muon/total?style=flat-square&label=downloads&labelColor=161616&color=2a2a2a" /></a>
  <img alt="Platform: macOS, Apple silicon" src="https://img.shields.io/badge/platform-macOS%20%C2%B7%20Apple%20silicon-2a2a2a?style=flat-square&logo=apple&logoColor=white&labelColor=161616" />
  <img alt="Built with Rust, Tauri 2 and React 19" src="https://img.shields.io/badge/built%20with-Rust%20%C2%B7%20Tauri%202%20%C2%B7%20React%2019-2a2a2a?style=flat-square&labelColor=161616" />
  <a href="https://github.com/tobischw/muon/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/tobischw/muon/ci.yml?branch=main&style=flat-square&label=CI&labelColor=161616" /></a>
  <a href="https://github.com/tobischw/muon/actions/workflows/release.yml"><img alt="Release build" src="https://img.shields.io/github/actions/workflow/status/tobischw/muon/release.yml?style=flat-square&label=release%20build&labelColor=161616" /></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-2a2a2a?style=flat-square&labelColor=161616" /></a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="docs/images/hero-light.png" />
    <img alt="Muon: the next generation of the IDE" src="docs/images/hero-dark.png" width="100%" />
  </picture>
</p>

<p align="center">
  <a href="https://github.com/tobischw/muon/releases/latest"><b>Download for macOS</b></a> &middot; <a href="#tour">Tour</a> &middot; <a href="#features">Features</a> &middot; <a href="#install">Install</a> &middot; <a href="#develop">Develop</a> &middot; <a href="#docs">Docs</a>
</p>

<p align="center">
  <img alt="Muon workspace: the threads sidebar with a scheduled thread and folders, a finished thread with its pinned widget and dev server above the composer, the landing page open in the built-in browser, and the dev server live in a terminal" src="docs/images/workspace.png" width="100%" />
</p>

<p align="center">
  <sub>Threads and scheduled work in the sidebar, a thread with its pinned widget and dev server, the result in the built-in browser, and the server's output in a terminal.</sub>
</p>

**Muon is the next generation of the IDE.** It is a development environment where agents write the code. You describe the work, follow every agent while it builds, and review the result.

Muon is not a code editor. The IDE was built around a text editor, because people typed every line. Muon is built around the agents that type it now. Files and diffs open read-only, and to change code, you talk to an agent. Every change comes from an agent, so every change has its reason in a transcript.

Everything else in the window helps you run many agents at once. Each task gets its own thread, with its own git branch, subagents, and event log. You can see what each agent is doing and when it's done.

| Idea | What it means |
| :--- | :--- |
| **Threads** | One thread per task. Threads run side by side with separate context. |
| **Subagents** | Agents split work across subagents, each with its own transcript, status, and cost. |
| **Worktrees** | Each thread works on a `muon/*` branch in its own worktree. Your checkout stays untouched until you merge, which Muon offers when a thread finishes. |
| **Checkpoints** | Every turn saves a checkpoint commit. Fork from any turn to try another approach. |
| **Permissions** | Ask, Auto-edit, or Auto-allow. Reads never ask, and approved rules are saved per project. |
| **Nothing lost** | Every change is appended to an event log, and reopening Muon restores every thread. |

## Tour

### Worktree diffs and checkpoints

Review a thread's changes in Monaco, then commit, merge, or fork from any turn.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/diff-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/images/diff-light.png" />
  <img alt="Monaco diff editor open beside an agent transcript and checkpoint divider" src="docs/images/diff-dark.png" width="100%" />
</picture>

### Questions, widgets, and processes

Answer an agent's questions, approve commands with reusable project rules, and keep running processes, the task list, and pinned widgets docked above the composer.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/interactive-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/images/interactive-light.png" />
  <img alt="Waiting thread with a multiple-choice question card, a permission request with an always-allow rule, a pinned widget, and its test loop live in a terminal" src="docs/images/interactive-dark.png" width="100%" />
</picture>

### External agents

Mention an agent that lives outside Muon, such as your company's own, and its reply shows in the thread under its name. The thread's agent can ask it too. Muon asks before any file leaves your machine.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/external-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/images/external-light.png" />
  <img alt="A thread where the user mentions River, an external agent, and the thread's agent asks River a follow-up question" src="docs/images/external-dark.png" width="100%" />
</picture>

### Your own models

Anthropic, OpenAI, Gemini, OpenRouter, and Amazon Bedrock are built in. Add Ollama, LM Studio, or a proxy as a JSON provider.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/providers-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/images/providers-light.png" />
  <img alt="Providers settings showing Anthropic, OpenAI, Gemini, OpenRouter, Amazon Bedrock, and local Ollama" src="docs/images/providers-dark.png" width="100%" />
</picture>

### Remote runners

Run threads on a machine you control with `muon-runner`, and follow them from the same window. They keep going while your laptop sleeps.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/runners-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/images/runners-light.png" />
  <img alt="Runners settings showing local Mac, connected remote Mac Studio and Linux build box, and unreachable GPU worker" src="docs/images/runners-dark.png" width="100%" />
</picture>

## Features

### Following agents

- **Sidebar and activity bar.** Threads, files, search, and other views share one floating sidebar, switched from an activity bar. Every view is a dock panel you can drag anywhere. Turn the bar off under Settings → Appearance.
- **Quiet transcripts.** Commands read as what they're for ("Check repo status"), in the agent's words or Muon's, with the command a hover away. Runs of calls that look around fold into one line, like "Ran 4 commands, read 2 files", that opens to the original calls, and thinking shows its first sentence until opened.
- **Live tasks.** Watch and edit an agent's plan while it works.
- **Steering.** Send guidance while an agent works, or pick a waiting message and choose **Interrupt now** to run it next.
- **Resume.** A turn cut off by Muon quitting or crashing says so and offers **Resume**.

### Planning ahead

- **Scheduled threads.** Start a thread when others finish or at a set time.
- **Reminders.** Ask an agent to remind you later. You get a notification, with no model call. See [`docs/scheduled-threads.md`](docs/scheduled-threads.md).

### Files and artifacts

- **Attachments.** Drop, paste, or pick files when starting a thread or a new project.
- **Artifacts open like files.** Open them as preview tabs, to the side, or in a new tab, or drag them into the dock.
- **Files and diffs, read-only.** Browse the worktree and review git diffs in Monaco. To change a file, ask an agent.

### Models

- **Model profiles.** With smart models on, subagents get a model sized to their work. A profile can mix providers per tier, for example Claude for hard and everyday work and Gemini Flash-Lite for quick work. See [`docs/model-routing.md`](docs/model-routing.md).
- **Keys stay local.** API keys are kept in `~/.muon/config.json` (mode 0600) and never in settings.

### Extensions and tools

- **Extensions.** Skills, providers, themes, commands, hooks, MCP servers, and panels come as extensions. The built-in ones are bundled and can be turned off. See [`docs/extensions-design.md`](docs/extensions-design.md).
- **Skills.** Folders of instructions in Claude Code's format, from the project, your own folders, or extensions. Agents load one when a task matches, and typing `/` in the composer starts one. The Skills panel shows which skill wins each name, turns skills on or off per project, and makes new ones. Share them in the repository or as a skill pack from the marketplace. See [`docs/skills.md`](docs/skills.md).
- **MCP servers.** Add a server in Settings, paste a Claude Code snippet, or import from Claude Code. Agents can propose a server too, and you add, edit, or cancel it.
- **Claude Code compatibility.** `CLAUDE.md`, `AGENTS.md`, `.claude/skills`, and MCP servers from `~/.claude.json` work as they are.

### Early and experimental

- **External agents** (early). Agents that speak [A2A](https://a2a-protocol.org/) 1.0 join a thread when you type `@name`. Extensions declare them. See [`docs/external-agents.md`](docs/external-agents.md).
- **Remote runners** (experimental, self-hosted). `muon-runner` runs threads on a machine you control. The desktop pairs with it and shows its threads like local ones. See [`docs/remote-runners.md`](docs/remote-runners.md).

## Install

[Download the latest release](https://github.com/tobischw/muon/releases/latest). Open the `.dmg` and drag Muon to Applications.

- **macOS on Apple silicon only**, for now.
- **Not notarized yet.** The first time, right-click Muon in Applications and choose **Open**. On macOS 15 and later, open it once, then choose **Open Anyway** in System Settings → Privacy & Security.
- **Updates itself** from GitHub releases. Muon checks on launch and every few hours, downloads in the background, and installs when you restart. See [`docs/releasing.md`](docs/releasing.md).

Add an API key in **Settings**, or set `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GEMINI_API_KEY`, or `OPENROUTER_API_KEY`. Bedrock uses your usual AWS credentials. To add Ollama, LM Studio, or a proxy, see [`docs/providers.md`](docs/providers.md).

To report a vulnerability, see [`SECURITY.md`](SECURITY.md).

## Develop

Install Rust, Node.js, pnpm, and the [Tauri v2 prerequisites](https://v2.tauri.app/start/prerequisites/), then:

```sh
pnpm install
pnpm tauri dev
```

| Command | What it does |
| :--- | :--- |
| `pnpm tauri dev` | Run the app with hot reload. Rust changes rebuild. |
| `pnpm dev:steady` | Run the app without hot reload or Rust rebuilds. |
| `pnpm exec tsc --noEmit && pnpm test` | Type-check the UI and run its tests. |
| `pnpm build` | Build the UI for production. |
| `cargo test --workspace` | Run every crate's tests: `-p muon-core` for the engine and its scripted end-to-end runs, `-p muon-harness` for the loop, tools and providers. |
| `cargo clippy --workspace --all-targets` | Lint the Rust workspace. |
| `pnpm gen:protocol` | Regenerate the UI's wire types from `protocol.rs`. |
| `pnpm marketplace` | Serve a local extension marketplace on port `7338`. |
| `pnpm site:dev` | Run the landing page in `site/` on port `1430`. |

[`CLAUDE.md`](CLAUDE.md) has the conventions for working in this repo.

### Architecture

Muon is a Tauri 2 shell around a Rust engine and a React 19 UI. The engine writes events to `~/.muon/threads/<id>/events.jsonl`, and the UI folds that stream in a pure reducer.

```text
crates/muon-protocol/   Wire types, generated into src/lib/protocol.generated.ts.
crates/muon-io/         Retries, guarded HTTP clients, and atomic writes.
crates/muon-harness/    Agent loop as a library: model providers, tools, permissions,
                        MCP, hooks, compaction, and routing. No UI, store, or git.
crates/muon-chamber/    Chamber, the protocol for shared projects, and its client.
crates/muon-extensions/ Extension manifests, validation, and installing.
crates/muon-core/       The engine that composes them, without Tauri or UI code.
  engine/               Thread turns, subagents, tasks, scheduling.
  runners/              One hub for local and remote runners.
  extensions/           Extension registry and marketplace client.
  chamber/              The host side of shared projects.
  git.rs, store.rs      Worktrees, checkpoints, diffs, and ~/.muon storage.
crates/muon-runner/     Headless binary for remote runners.
src-tauri/              Thin Tauri shell and the bundled extensions.
src/                    React UI: reducer, dock panels, and one folder per feature.
site/                   Landing page.
tools/                  Brand generators, UI harness, and marketplace servers.
```

## Docs

| Document | Topic |
| :--- | :--- |
| [`docs/providers.md`](docs/providers.md) | Model providers, local models, and proxies |
| [`docs/model-routing.md`](docs/model-routing.md) | Smart models and model profiles |
| [`docs/extensions-design.md`](docs/extensions-design.md) | Extension architecture, manifest, and SDK |
| [`docs/marketplace-protocol.md`](docs/marketplace-protocol.md) | Hosting an extension marketplace |
| [`docs/scheduled-threads.md`](docs/scheduled-threads.md) | Scheduled threads and reminders |
| [`docs/external-agents.md`](docs/external-agents.md) | External agents over A2A |
| [`docs/remote-runners.md`](docs/remote-runners.md) | Local and remote runners |
| [`docs/releasing.md`](docs/releasing.md) | Releases and auto-updates |
| [`docs/site.md`](docs/site.md) | The landing page and docs site on GitHub Pages |
| [`SECURITY.md`](SECURITY.md) | Reporting a vulnerability |

## License

MIT. See [LICENSE](LICENSE).
