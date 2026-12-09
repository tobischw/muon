# Runners: local and remote agents behind one hub

Today every thread runs in the desktop's engine, and stops when Muon quits. Runners let a thread run somewhere else, such as an always-on machine, a VM or (later) a background daemon on the same Mac, while the desktop shows it exactly as it shows a local thread: the same tree, transcript, replay and panels.

Since multiplayer (`docs/multiplayer/`), a runner is also a Chamber host: a host that stays on. It's set up with `muon-runner up` and added in Muon with the owner invite `up` prints, over the same Chamber session as anyone joining a shared project (§15). HTTP v1 (§5), paired with a token, stays for now because it's the only way to run this Mac's projects on a runner (§15.5).

Code: `crates/muon-core/src/runners/` (hub, transports, runner host, auth, journal, git sync), `crates/muon-core/src/engine/hosting.rs` (what a runner needs from the engine), `crates/muon-core/src/git/bundle.rs`, and `crates/muon-runner/` (the headless binary: a command line around `runners::Host`). The host lives in muon-core so the end-to-end tests (`engine/e2e/runners.rs`) can serve a runner with a scripted model in-process.

## 1. Goals and non-goals

Goals for this slice:
- **The engine is a runner.** `muon_core::Engine` is what a runner runs, on this machine or another. The desktop talks to every runner through one interface: the same commands and the same Envelope stream.
- **One hub.** The desktop merges every runner's stream, the local runner's included, into the one local-seq Envelope stream and history the UI already folds. Commands are routed by the thread's runner. The UI and the reducer don't change.
- **Self-hosted remote runners.** `muon-runner` on a machine you control keeps threads running overnight, through multi-hour migrations, or as a large parallel fleet, while the desktop is closed.
- **Nothing that blocks a hosted service or collaboration later** (§12).

Non-goals for now:
- A hosted runner service.
- Steering from Slack, GitHub or a phone.
- Schedules that depend on threads on another machine (§9).
- Collaboration features (§12 only keeps the design open for them).
- Shipping the local runner as a daemon (§3.3 describes how it would work).

External A2A agents (`engine/external/`) are a different thing. They take part in a thread; they don't host Muon threads, and runners aren't built on them.

## 2. Architecture

```text
 UI (React) ──invoke──▶ Tauri commands
                           │ thread commands            engine-wide commands
                           ▼                            (settings, providers, extensions…)
                         Hub ─────────────────────────▶ local Engine
                    ┌──────┴────────┐
          Transport (trait)   Transport (trait)
          InProcess            Http (SSE + POST)
                │                    │
          local Engine          muon-runner ── Engine (its own ~/.muon-runner)
```

- **Runner**: an `Engine` plus the commands in §5 and an ordered event stream. A runner is *local* when it runs in the desktop's process (`InProcess`), *remote* when reached over HTTP (`Http`).
- **Transport** (`runners/transport.rs`): `call(command)`, `subscribe(after)` and, for runners that don't share the desktop's disk, `push_bundle` / `pull_bundle` for git (§7). `InProcess` and `Http` both implement it; the hub doesn't know which is which beyond `shares_disk()`.
- **Hub** (`runners/hub.rs`): owns the links to every runner. For each one it keeps a cursor, a status and, when the runner doesn't share our disk, a persisted mirror of its stream. It re-sequences every runner's envelopes into one stream with local seqs, so `snapshot` and the live `muon://event` channel look exactly as before. It routes each command to the runner that owns the thread, permission request, question, proposal or process it names.
- **Runner host** (`runners/host.rs`): serves an Engine over HTTP for `muon-runner`. It checks the caller's identity (§10), journals the stream (§6) and dispatches commands with the same `dispatch` function the in-process transport uses.

Every thread command takes this path, local ones included. The difference between local and remote is only the transport and whether the runner shares our disk.

### 2.1 What is per-runner and what is desktop-only

| Per runner (on the runner, reached through the hub) | Desktop only (the desktop's own engine, not routed) |
|---|---|
| Threads, subagents, transcripts and their event logs | The window, menus, notifications, drafts, open tabs, dock layout |
| Worktrees, branches, checkpoints, diffs, file reads | The list of runners and their tokens; the default target |
| Processes agents start, and their output | The user's checkout of each project; merging into it |
| Permissions, `ask_user`, widgets, task lists | Project list and project folders on this disk |
| Schedules and the scheduler | Extension UI (frames, panels, code hooks that run in the UI) |
| Provider keys, model lists, and which provider pays | Marketplace browsing and installing on this machine |
| Installed extensions, skills, MCP servers, settings | Model-usage counts, collapsed folders (client-side state) |

The local runner and the desktop share one `Engine` and `~/.muon` today, so the engine-wide calls (settings, providers, extensions, marketplace, project context) go straight to that engine and aren't routed. Remote runners have their own settings, keys and extensions; editing them from the desktop is deferred (§13).

### 2.2 Thread target

Every thread has a target: the local runner or `remote(runnerId)`. It's chosen at creation (`create_thread { target }`, or the `runners.defaultTarget` setting, which is `local` by default) and never changes. The hub writes it into `AgentInfo.runner` when it relays a remote runner's `spawned` events; it's absent for the local runner, so old logs replay unchanged.

## 3. Runners

### 3.1 The local runner

`InProcess` wraps the desktop's `Engine`. Its sink fans each envelope out to subscribers; `subscribe(after)` takes the engine's history (under the emit lock, through `snapshot_for_ui`) and continues with live events above its `last_seq`. The local runner shares our disk: no mirror, no git sync. Its own `~/.muon/threads/*/events.jsonl` is the record, and the hub replays it from the start at each launch.

Cost: the hub keeps its own merged history, so local events are held in memory twice (once by the engine, once by the hub). Deltas are merged in both, so this grows with structure, not tokens.

### 3.2 Remote runners

`muon-runner up` (or `serve`) runs an `Engine` over its own data dir (`~/.muon-runner` by default): its own `config.json` (provider keys), `settings.json`, extensions, threads and worktrees, and `runner.json`, the setup `up` saved (§15.1). It listens on `127.0.0.1:7390` by default, or on its Tailscale address when `up` was told to. Reach it over an SSH tunnel (`ssh -L 7390:127.0.0.1:7390 host`), Tailscale or a relay; binding elsewhere takes `--bind`. The desktop uses plain `http://` only to loopback and Tailscale addresses (§11), and plain `ws://` for Chamber also on the local network; anything else needs TLS, through a relay or a TLS proxy.

It loads the extensions bundled with the app and whatever is installed in its data dir. The bundled ones are found at `--extensions <dir>`, else `../share/muon-runner/extensions` from the binary's folder (where the install script and the Docker image put them), else an `extensions` folder beside the binary. Project extensions come with the repo.

### 3.3 Later: the local runner as a daemon

To keep local agents running after the app quits, the local runner can move out of process: `muon-runner serve --data ~/.muon --shares-disk`, started by launchd (or as a Tauri sidecar), listening on a Unix socket or loopback port with a token the app holds. The hub would connect with the `Http` transport and treat it as sharing the disk (no mirror, no git sync). The desktop's engine-wide services would then either move to that daemon too or stay in the app with a narrowed engine. Not shipped in this pass.

## 4. Wire: desktop UI ↔ hub (source of truth for the UI)

Tauri commands (typed wrappers in `src/lib/api.ts`):

| Command | Arguments | Returns |
|---|---|---|
| `list_runners` | | `RunnerSummary[]`, the local runner first |
| `add_runner` | `name`, `url`, `token` | `RunnerSummary`; fails if the runner refuses the token. HTTP v1 only ("Older runners") |
| `join_project` | `invite` (an owner invite from `up` or `pair`), `name` | `JoinStatus`; then `await_admission`. Adds a Chamber runner of kind `own` (§15.3) |
| `list_runner_profiles` | | `RunnerProfile[]`, for Add a runner's `up --profile` line |
| `remove_runner` | `runnerId` | `void`. Its mirrored threads disappear from this desktop; they keep running on the runner |
| `runner_status` | `runnerId` | `RunnerSummary` |
| `set_default_runner` | `runnerId` (`"local"` for this machine) | `void` |
| `create_thread` | as before, plus optional `target` (runner id; absent means the default target) | thread id |
| `schedule_thread` | as before, plus optional `target` | thread id |

Every other thread command (`send_message`, `cancel_agent`, `resolve_permission`, `answer_question`, widgets, `configure_agent`, `archive_thread`, `delete_thread`, schedules, code and process queries, …) keeps its name and arguments; the hub routes it.

Types (`protocol.rs` ↔ `protocol.ts`):

```ts
type RunnerSummary = {
  id: string;          // "local" for this machine
  name: string;
  url: string;         // "" for the local runner
  local: boolean;
  isDefault: boolean;  // new threads go here unless told otherwise
  state: RunnerState;
  error?: string;      // why it's unreachable or refused
  kind: "own" | "shared";  // own: paired with a token or added with an owner invite
  you?: MemberInfo;    // who you are on a Chamber host
  projects?: SharedProjectRef[];
  profile?: string;    // the runner profile's title, as the host's welcome says it
  sandboxed?: boolean; // the host says it runs in a container or VM used for nothing else
};
type RunnerState = "connected" | "connecting" | "unreachable" | "authFailed";

// AgentInfo gains:
runner?: string;       // the runner the thread runs on; absent = this machine
// Envelope gains:
by?: string;           // who caused it, when it was a person on a remote runner (§12); absent = the local user
// EngineEvent gains:
{ type: "runnerStatus"; runner: RunnerSummary }   // transient, whenever a runner's state changes
```

Settings (`preferences.rs`, category Computers): `runners.list` (JSON, `[{ id, name, url, kind?, hostKey? }]`, managed by the commands above; an entry with a `hostKey` is reached over Chamber) and `runners.defaultTarget` (`"local"` or a runner id). Tokens are only in `~/.muon/config.json`, under `runner:<id>`.

What the UI should know:
- A remote thread's `cwd` is a path on the runner. Opening it in a local editor or terminal won't work.
- While its runner is unreachable, a remote thread stays visible with its last known state. Commands to it fail with "<runner> is unreachable" (§8).
- Code panels (Changes, diffs, files, search) query the runner, so they need it reachable. Branches and checkpoints are also synced home (§7) for merging and offline use with git.

## 5. Wire: hub ↔ runner (HTTP, version 1)

Every request carries `Authorization: Bearer <token>`. Responses are JSON unless stated. Errors are `{ "error": "..." }` with 401 (unknown or revoked token), 403 (the identity's role doesn't allow it), 404, 409 or 500.

| Method and path | Body | Response |
|---|---|---|
| `GET /v1/hello` | | `{ protocol: 1, version, identity: { id, name, role } }` |
| `GET /v1/stream?after=<n>` | | `text/event-stream`. Each SSE `data:` line is one `Frame`. `: ping` comments every 15 s |
| `POST /v1/call` | a `Command` | the command's result as JSON (`null` for none) |
| `POST /v1/projects/<projectId>/bundle?name=<name>` | a git bundle | `{ head }`; 409 when its prerequisites are missing |
| `POST /v1/threads/<threadId>/bundle` | `{ have: [sha] }` | the bundle (`application/octet-stream`), or 204 when there's nothing new |

```ts
type Frame =
  | { type: "event"; n: number; envelope: Envelope }   // n: the runner's stream position
  | { type: "engine"; event: EngineEvent };            // live only, never replayed

type Command = { method: "createThread"; projectId; prompt; options; attachments; shareWith; focusFile; base? }
  | { method: "sendMessage"; agentId; text; mode; attachments; shareWith; focusFile }
  | { method: "cancel"; agentId } | { method: "resolvePermission"; requestId; decision } | …
```

`Command` (`runners/wire.rs`) has one variant per thread command in §4, with the Tauri command's arguments, plus `listThreads` (the runner's threads, for reconciling deletes). Its JSON is tagged by `method`, fields in camelCase. The in-process transport passes the same values without serializing them.

## 6. Streams, seqs and the cursor

- **On the runner**, the host's journal (`<data>/stream.jsonl`) records every envelope the engine delivers, in order, each with its stream position `n` (1, 2, 3, …, persisted, never reused). Deltas aren't merged and `deleted` events are kept, so a replay from any `n` has no gaps and no repeats, across runner restarts. (The engine's own seqs can't serve as the cursor: merged deltas keep their first seq, deleted threads' events vanish, and after a restart the next seq can go below one a client already saw.) For the in-process transport `n` is the engine's seq; it never reconnects, so the merging doesn't matter.
- **In the hub**, each envelope gets the next local seq and is pushed into the hub's history and to the UI. `snapshot` returns that history and the last local seq, as before. Local seqs are per session: the UI reloads the snapshot on launch.
- **Cursor**: one per runner, the last `n` applied. Frames at or below it are dropped, so overlaps after a reconnect are harmless. For remote runners the hub also appends each envelope, with `seq = n`, to a mirror store (`~/.muon/runners/<runnerId>/threads/<thread>/events.jsonl`). At launch it replays the mirror and resumes at the highest `n` there (or the saved cursor, written when a thread is deleted). Deltas are buffered like local logs, so a crash can lose the last streamed text, but never repeats an event.
- **Engine events** of a remote runner are live only. The hub forwards `processOutput`; the others describe the runner's own settings and are dropped.

## 7. Git sync (remote runners only)

The local runner works on the user's repo as today. A remote runner doesn't share our disk, so code moves as git bundles over the connection:

- **Desktop → runner, at create or schedule.** The hub bundles the project's `HEAD` (`git bundle create`, which only reads the repo), incremental against the last commit sent to that runner when it can, and posts it. The runner keeps one repo per project (`<data>/repos/<projectId>`, its own), fetches the bundle, and creates the thread's worktree from that commit (`createThread { base }`).
- **Runner → desktop, at each checkpoint and turn end**, on connect, and before a merge, the hub asks for the thread's branch and `refs/muon/<thread>/*`, saying which of those commits it already has. The runner bundles only what's new. Locally:
  - `refs/muon/<thread>/*` (checkpoints) are fetched under the same names.
  - The branch `muon/<slug>-<id>` is fetched as a fast-forward under the same name. If the local branch moved on its own or is checked out, it's left alone and the runner's tip goes to `refs/muon/<thread>/remote` instead, with a notice.
  - Only refs under `refs/heads/muon/` and `refs/muon/` are ever written, branch names from the runner are checked, and the user's checkout is never touched.
- **Merge** of a remote thread syncs first, then merges the branch into the user's checkout straight away, with the repository's hooks off: the branch was written on another machine and can change hook scripts kept in the tree. A local thread's Merge asks its agent to do the merge (bringing the checkout's branch in, resolving conflicts, running checks, then merging into the checkout), but a remote agent can't reach the checkout on this Mac, so remote threads keep Muon's direct merge. **Update** still goes to the remote agent, which brings in its own copy of the project's branch.
- **Fork** of a remote thread happens on its runner, from the runner's checkpoint.

## 8. Failure modes

| What happens | Behaviour |
|---|---|
| Runner unreachable | Status `unreachable` (`runnerStatus` event); the hub retries with backoff from 0.5 s up to 30 s. Its threads stay visible, read from the mirror. Commands to them fail with "<name> is unreachable". They aren't queued: a message sent hours later could act on stale state, and the user can't see a queue that lives only in the desktop. |
| Token refused | Status `authFailed`; no retries until the runner is re-added with a new token. |
| Desktop closed | The runner keeps working and journaling. At launch the hub replays the mirror and resumes the stream at its cursor. |
| Connection drops mid-turn | Resumes after the cursor: no gaps, no repeats. |
| Runner restarts | Threads that were working are marked `interrupted` by the runner's engine, as the desktop does after a quit. The journal keeps `n` growing. |
| Thread deleted on the runner while the desktop was away | The `deleted` frame is in the journal; the hub also compares its mirrored threads with `listThreads` on connect and drops the ones that are gone. |
| Both sides edited the branch | The runner's tip goes to `refs/muon/<thread>/remote`; the local branch is kept (§7). |
| Runner's data dir wiped | `listThreads` comes back empty and the mirrored threads are dropped; branches already synced stay in the user's repo. A cursor beyond the new journal is detected (the runner says where its journal ends in `hello`) and reset to 0. |
| Runner removed from the desktop | Its mirror and token are deleted; threads keep running there. |

## 9. Scheduling

A scheduled thread created with a remote `target` is created by the runner's scheduler (`scheduleThread` command) and fired there; schedule edits, Run now and cancel are routed to it like any thread command. Dependencies must be threads on the same runner. Waiting for a thread on another machine (local ↔ remote, or two runners) is out of scope for this slice: the runner's scheduler can't see them, and `schedule_thread` refuses dependencies on other runners.

**Recurring schedules** (scheduled-threads.md §9) of a runner's own projects live on the runner, in its data dir, and fire there: `muon-runner up` (and `serve`) runs the scheduler while serving, so "every Monday at 9:00" runs with no desktop open. Each keeps its author's time zone, so 9:00 is their 9:00 on a runner set to UTC. Fetch first fetches in the runner's clone, from the remote it can reach. Members see the list as a project item and change it through the runner (`createRecurring`, `updateRecurring`, …). Runs missed while the runner was down follow the runner's own `threads.missedRunGraceHours`. HTTP v1 runners don't hold recurring schedules; a schedule for this Mac's project fires on this Mac.

## 10. Auth, pairing and identities

- Over Chamber (the default since multiplayer M1), `muon-runner up` and `muon-runner pair` print an **owner invite**: a signed link for another device of the runner's owner. The device redeems it, both sides show a six-digit code, and the owner admits it at `up`'s prompt or with `muon-runner admit <code>` (docs/multiplayer/protocol.md §2.4–2.7). The rest of this section is HTTP v1.
- `muon-runner pair-token --name "Laptop"` (also while serving) creates a **client**: an id, a display name, a role, and the SHA-256 of a fresh 256-bit random token. It prints the token once. The runner keeps only the hash, in `<data>/clients.json` (mode 0600).
- `muon-runner clients` lists clients; `muon-runner revoke <id>` revokes one without affecting the others. A running runner reads `clients.json` again when it changes, and a revoked client's open stream closes at its next ping (15 s). Single-user is the case with one client.
- The desktop stores the token in `~/.muon/config.json` (`runner:<id>`, mode 0600), never in `settings.json`.
- Each request is checked against every live client in constant time. The connection knows its **identity** (`{ id, name, role }`), and commands run with it.
- **Roles**: `runners::auth::authorize(identity, project, action)` is called at the command boundary for every command, with an action of `view`, `send`, `approve` or `admin` and the project the command is about (for an answer to a permission request, question or proposal, the project of the agent that asked). Today the only role is `owner`, which may do everything.

## 11. Security

- **A runner executes code.** Anyone holding a valid token can make it run shell commands as the runner's user. It binds `127.0.0.1` by default; expose it only through an SSH tunnel, Tailscale or a TLS proxy.
- **Plain http only where the network is private.** The desktop takes an `http://` URL only when its host is, or resolves only to, a loopback address (an SSH tunnel) or a Tailscale address (`100.64.0.0/10`, `fd7a:115c:a1e0::/48`, so MagicDNS names work), whose traffic WireGuard encrypts. Any other host needs `https://`. This is checked on every connect, so a runner added earlier with a LAN `http://` URL shows as unreachable with the reason until it's re-added. Chamber's `ws://` may also go to the local network, since it carries no token and its Noise session pins the host key (multiplayer/protocol.md §3.2).
- **The desktop trusts a runner with its threads, not its disk.** Agent, thread and request ids in a runner's stream must have the engine's own shape (letters, digits and `_`); an agent whose id is anything else, belongs to this machine or another runner, or whose branch isn't a `muon/` branch of its own is ignored and logged. The mirror store refuses ids that aren't plain names as well. Answers, stream events and bundles from a runner have size limits.
- **The runner's server** closes connections that don't send a request's headers within 10 s and serves at most 64 connections at once. A command is authorized before anything it causes, including checking out a new thread's base.
- **Tokens** are random 256-bit values, stored hashed on the runner, compared in constant time, never logged, and revocable one at a time.
- **No keys on the wire.** The desktop never sends provider keys. The runner uses its own (`muon-runner set-key <provider>`, or the usual environment variables). Which keys pay is decided by one function on the runner (`Engine`'s provider registry), so per-person keys or budgets can come later without touching the wire.
- **Git**: the desktop writes only `refs/heads/muon/*` and `refs/muon/*`, checks branch names from the runner, and verifies bundles before fetching them. Bundles are written to owner-only temporary folders. Muon's own git calls on either side (fetching bundles, checkpoints, worktrees, status, the merge of a remote thread) run with hooks and fsmonitor off and without provider keys in their environment.
- **Permissions** are decided on the runner, with the runner's rules, and answered by whoever has `approve`.

## 12. Collaboration later: what this design keeps open

Not built now. The pieces that make it possible:

- **Identity, not one shared secret**: one client entry per person or device, revocable separately (§10).
- **Authorship**: `Envelope.by` is the identity id of whoever caused an event on a remote runner, absent for the local user. Today it's set on events emitted while a command runs (a queued message, a cancelled message, an archive, a delete, a rename); events the agent emits later in reply (the permission's resolution as the agent records it, the next user message turn) aren't attributed yet.
- **The runner is the source of truth for shared work.** Any number of clients can subscribe to one runner and see the same stream. Commands interleave safely: the first answer to a permission or question wins, and a second gets "This request is no longer pending".
- **Roles** have their check in place (§10).
- **Per-person vs shared state.** Client-side: drafts, open tabs, layout, collapsed folders, model-usage counts. On the runner: threads, transcripts, schedules, project settings, pinned widgets.
- **Whose keys pay**: the runner's, shared, for now (§11).
- **Code access**: collaborators work in the runner's worktrees through the code commands; nothing assumes the desktop holds the only copy.

## 13. What doesn't work remotely yet

- Extension UI that runs in the desktop: panels and frames show, but code hooks registered by an extension's page (`extensionHookCall`) only run for local threads. Hooks from MCP servers and manifests run on the runner.
- Editing a remote runner's settings, provider keys, extensions or MCP approvals from the desktop. Use the runner's files or CLI.
- Project context documents for remote threads are the runner's own.
- Thread folders for an HTTP v1 runner's threads: they stay at the top level (the folder list is the desktop's). A Chamber runner's own projects keep their folders, which reach everyone in them (multiplayer/what-is-shared.md).
- Opening a remote thread's worktree locally (only its branch is synced).
- Cross-machine schedule dependencies (§9).
- Compacting the runner's journal; it grows with the work done, and a reconnect reads it from the start.
- Streaming bundles: they're held in memory on both sides (up to 1 GB), fine for typical repositories.
- Fetching the base from a remote the runner can reach itself, instead of a bundle.
- A hosted runner service; steering from Slack, GitHub or a phone; the local runner as a daemon (§3.3).

## 14. Running a runner by hand

From a checkout, without installing:

```sh
cargo build -p muon-runner
R=target/debug/muon-runner
$R up --extensions src-tauri/resources/extensions   # asks, then prints the owner invite
# or, without questions:
$R up --yes --name dev-box --projects ~/projects --profile muon.runners/personal --extensions src-tauri/resources/extensions
```

Paste the invite in Muon (Add a runner → A server I control). For HTTP v1: `$R pair-token --name Laptop`, `$R serve --extensions src-tauri/resources/extensions`, then Older runners with `http://127.0.0.1:7390` and the token; `curl -H "Authorization: Bearer $TOKEN" http://127.0.0.1:7390/v1/hello` checks the token.

## 15. Setting a runner up

### 15.1 `muon-runner up`

`up` is the one command to get going. The first time (no `<data>/runner.json`, or `--reconfigure`) it asks, in this order:
1. **A name** (default: the hostname). The host opens under it, and invites and the computer indicator show it.
2. **A runner profile** (§15.2), from the runner's enabled extensions, or none.
3. **Where projects live** (default: the profile's, else `~/projects`).
4. **How it's reached:** Tailscale when `tailscale ip -4` answers (the runner then listens on that address), else a relay address, else nothing for an SSH tunnel.
5. **Provider keys** the profile names that have none, read without echo and saved with `set-key`'s semantics.

Then it saves `runner.json` and serves:
- Every git repository directly in the projects folder (or the folder itself, if it's one) is added as a project, and shared under the profile's policy if it isn't shared yet, so the owner's devices see it. The folder is looked at again every minute; cloning into it is how a project is added.
- Until one of the owner's devices is admitted, it prints an owner invite and a QR code of it (`qrcode`, no image dependencies).
- With someone at the terminal, each device in the waiting room is printed with its code and admitted on `y`. With `--yes`, it prints the `muon-runner admit <code>` line instead.

Flags: `--yes` (ask nothing: flags, then what's remembered, then the profile, then defaults), `--reconfigure`, `--name`, `--projects`, `--profile`, `--tailscale` / `--no-tailscale`, `--bind`, `--addr`, `--relay`. A listener on every interface (Docker) is named in invites as loopback. `invite`, `pair` and `team-invite` read `runner.json` too: the same name and addresses, and the profile's sharing preset when `invite` isn't given a role, expiry or uses.

`muon-runner service --print [--systemd|--launchd]` prints a user service that runs `up --yes`: a systemd user unit, or a launchd agent logging to `<data>/runner.log`. It's printed, not installed.

Code: `crates/muon-runner/src/{setup,up,ask,service,qr}.rs`. Setup resolution is pure (`setup::resolve`), and `up::start` takes the answers through an `Ask` trait, so tests script them.

### 15.2 Runner profiles

`contributes.runnerProfiles` (schema: `docs/schemas/muon-extension.schema.json`; validation: `extensions/runner_profiles.rs`; `Engine::runner_profiles()`):

| Field | What it sets |
|---|---|
| `projects` | The default projects folder (`/…` or `~/…`) |
| `turns` | Whose keys pay for its shared projects' turns: `host` (default) or `members` |
| `dailyBudget` | Each person's daily budget on the runner's keys; only with `host` |
| `sandbox` | The runner is a container or VM used for nothing else: projects allow admins terminals (`shell: admin`), and the host's welcome says `sandboxed`, which the computer indicator shows |
| `listed` | Projects are `discoverable`: listed for the runner's members, who may ask to join (`listJoinable`) |
| `providers` | Provider ids whose keys `up` asks for |
| `relays` | Relays it registers with, after `multiplayer.relays` |
| `sharingPreset` | A preset (the extension's own, or `<extensionId>/<presetId>`): its floor goes into the policy, and its role, expiry and uses become `invite`'s defaults |

A profile takes effect only when the runner's owner picks it in `up`, so its consent line is low risk. `muon.runners` ships Personal server (host keys), Team server (members' keys, listed, the Small team preset) and CI box (host keys, $20 a day, sandbox). The runner's welcome carries the profile's title (`host.profile`) and `host.sandboxed`; the hub passes them on in `RunnerSummary`, and Settings → Computers shows the profile.

### 15.3 Adding it in Muon

Settings → Computers (or ⌘K) → Add a runner offers:
- **A server I control:** the install line and `muon-runner up --profile <picked>`, then a field for the link `up` printed. Only an owner invite is accepted there. It goes through `join_project`; the hub notes the host's key, and when the device is admitted saves the runner with `kind: "own"` and the pinned host key. Any entry with a host key is reached over Chamber.
- **My team's server:** opens Join a project, which lists the team extensions' servers (`listJoinable`, `requestJoin`) and takes pasted links. Being let in to a team's server adds it as a runner of kind `shared`. So joining from the directory and adding a runner are the same thing, in one list.
- **This Mac:** explains sharing, and opens Share for the open project.

HTTP v1 pairing is under **Older runners**, in the same dialog.

### 15.4 Prebuilt binaries

Every release attaches `muon-runner-<target>.tar.gz` for `aarch64-apple-darwin`, `x86_64-unknown-linux-gnu` and `aarch64-unknown-linux-gnu` (each with `bin/muon-runner`, `bin/muon-relay` and `share/muon-runner/extensions`), `SHA256SUMS` and `install-runner.sh` (`docs/releasing.md`). The install script picks the tarball for `uname`, checks it against `SHA256SUMS` before unpacking, and installs to `~/.local` or `--prefix`, without `sudo`. It never pipes anything to a shell; the docs download it to a file first. The `Dockerfile` at the root builds a non-root Debian image with `git` that runs `up --yes` with the CI box profile; no image is published.

### 15.5 Next: moving a project to a runner

Not built. Today a Chamber runner serves the projects in its own folder, and only an HTTP v1 runner can take threads of a project that lives on this Mac (§7). To close that gap and then retire HTTP v1 (multiplayer plan §5):

- **Run on a runner** (a thread of this Mac's project, on one of your Chamber runners): carry §7's git sync over Chamber. The hub's `push_bundle` / `pull_bundle` become `SharedTransport` methods that send bundles as blobs (a new `BlobPurpose::Bundle`) with `pushBundle { project, name }` and `pullBundle { thread, have }` messages. They're owner-only (`admin` on the runner's own projects is not enough: the project isn't shared), size-limited and verified exactly as over HTTP. `createThread { base }` stays as it is. The project menu's **Run on…** and the composer's Runs on picker then list your Chamber runners too.
- **Move to a runner** (the whole project): `importProject { name, from }` on the runner, owner-only, where `from` is a bundle of every branch (`git bundle create --all`) or a remote URL the runner can fetch itself (preferred when there is one, so large repositories don't travel through the desktop). The runner clones into its projects folder, registers the project and shares it under its profile's policy; the desktop then shows the project on the runner and offers to hide this Mac's copy. Threads already on this Mac stay here.
- Tests: an e2e test over localhost Chamber that runs a thread of a desktop project on a runner and merges its branch back, and one that imports a project and starts a thread in it; the security tests that a member who isn't the owner can't push or import.
