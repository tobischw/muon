# Muon

A desktop harness for coding agents, built around following what agents are doing: a live tree of threads, subagents and forks, each with its status, current activity, elapsed time and cost.

## Develop

```sh
pnpm install
pnpm tauri dev          # run the app
cargo test --workspace  # engine tests (includes an end-to-end scripted run)
pnpm test               # UI reducer and formatter tests
pnpm site:dev           # the landing page in site/ (port 1430); pnpm site:build for site/dist
pnpm marketplace        # the local extension marketplace on :7338/v1, with search and publishing (tools/marketplace); the default source in dev builds only
pnpm mock-marketplace   # the static test marketplace on :7337/v1 (neither starts with tauri dev; tests: pnpm test:marketplace)
```

Add an API key in Settings, or set `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GEMINI_API_KEY` or `OPENROUTER_API_KEY`. To add other model providers (Ollama, LM Studio, a proxy), see [docs/providers.md](docs/providers.md).

## Layout

```text
crates/muon-core/   the agent engine. No UI code; everything is testable without Tauri.
  protocol.rs       the event and command types shared with the UI (mirrored in src/lib/protocol.ts)
  engine/           Engine (the public API), the agent loop, subagent delegation, recovery
  provider/         model providers: definition files, model lists, one translator per wire API
  tools/            read/write/edit files, glob, grep, bash, skills
  permissions.rs    when to ask, and "Always allow" rules
  git.rs            worktrees, checkpoints, diffs, commit, merge
  store.rs          ~/.muon on disk
  extensions/       extension registry: manifests, enablement, installs, the effective set
src-tauri/          thin Tauri shell: commands call the engine; events go to the window
  resources/extensions/  bundled first-party extensions (muon.providers, muon.building, …)
src/                React UI
  lib/              protocol types and typed command wrappers
  store/            a pure reducer that folds engine events into agent state
  features/         agents tree, chat transcript, inspector (changes, files)
```

## How it works

- **Everything is an event.** The engine publishes every change as an `Envelope` (spawned, status + activity, text and thinking deltas, tool started/finished, permission asked/answered, checkpoint, finished). The UI never polls; it folds the stream. The same events are appended to `~/.muon/threads/<id>/events.jsonl`, so reopening the app replays exactly what you saw.
- **One worktree per thread.** In a git repository, each thread works on its own branch in `~/.muon/worktrees/`, so threads never trample each other or your checkout. Commit and merge when you're happy.
- **Checkpoints and forks.** At the end of every turn the worktree is saved as a commit (from a throwaway index, so your branch and index are untouched). Forking a thread at a turn starts a new worktree from that checkpoint with the conversation up to that point.
- **Subagents.** The `task` tool starts subagents that run in parallel, each a full agent in the tree with its own transcript. Stopping a thread stops its subagents.
- **Permissions.** Reads and known read-only commands never ask. Modes: Ask, Auto-edit, Auto-allow. "Always allow" saves a project rule such as `pnpm test *`; rules never match commands that chain or redirect.
- **Compatible with Claude Code setups.** `CLAUDE.md`, `AGENTS.md` and skills in `.claude/skills` and `~/.claude/skills` are picked up as-is.
- **MCP servers.** Add one in Settings → MCP servers: paste a Claude Code snippet or fill in the form, pick "This project" (written to `.mcp.json`) or "All projects", and see what it runs before saving. "Import from Claude Code" brings over the servers in `~/.claude.json`. Ask an agent to "connect Linear" and it proposes a server in the transcript for you to add, edit or cancel. Tokens you type are kept in `~/.muon/config.json`, never in `.mcp.json`. A running thread gets new tools with your next message. Servers in a project's own `.mcp.json` run once you approve them.
- **Nothing is lost on quit.** History is saved after every tool round; a turn interrupted by quitting is summarized back to the model from the event log when you continue.
