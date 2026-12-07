# Multiplayer: implementation plan

How to build Chamber 0.1 ([`protocol.md`](protocol.md)) and the experience in [`ux.md`](ux.md) in Muon: in milestones, split into packages that several agents can work on at once without editing the same files.

Read `CLAUDE.md` ("Working with several agents") first. The rules that matter most here:
- Each package owns its files. Shared files take only small additive changes, re-read right before editing.
- `cargo build --workspace` stays green after every step.
- Each agent uses its own `CARGO_TARGET_DIR`.
- Run `rustfmt` only on the files you touched.

## 1. Where things live

Multiplayer is core, not an extension. It's identity, permissions, the engine loop and the host itself, which `CLAUDE.md` keeps in core. Extensions get read access to it in M2: a `members` API so extension panels can show who's here, and later a contribution point for directories of hosted servers.

A shared project runs its turns in one of two modes (protocol §9.1):
- **`members`** (the default when sharing from a desktop): each person's Muon calls the model for their own turns, with their own keys, and sends every tool call to the host.
- **`host`** (the default for `muon-runner` and hosted servers): the host calls the model with its own keys, under budgets.

Both modes share one loop. The engine's agent loop talks to a `TurnHost`. The local implementation is today's code. The remote one sends tool calls and steps to a Chamber host, and the host serves them through the same local implementation. So a remote loop's tool calls take exactly the code path the host's own loop takes, permission checks included.

New code:

| Path | What |
|---|---|
| `crates/muon-chamber/src/` | The protocol: keys, invites, members, audit log, the Noise session, framing, the WebSocket server and client, rate limits. Redaction and the host side are in `crates/muon-core/src/chamber/` |
| `crates/muon-core/src/engine/turns/` | The seam between the agent loop and the project it works on: the local `TurnHost`; serving remote turns on the host (leases, offers, pause and takeover); the remote `TurnHost` a client's loop uses |
| `crates/muon-core/src/engine/multiplayer/` | What the engine does differently in shared projects: fenced authorship, roster notes, the permission floor, `host`-mode budgets |
| `crates/muon-core/src/engine/e2e/` | New end-to-end tests: `multiplayer.rs`, `remote_turns.rs`, `chamber.rs`, `chamber_security.rs`, `hostile_host.rs` |
| `src/features/multiplayer/` | The UI: share and join dialogs, the waiting room, the members panel, the computer indicator, authorship in transcripts, paused turns and takeover |
| `crates/muon-relay/` (M2) | The self-hostable relay binary |

The UI never speaks Chamber. The Rust hub does, and hands the UI the same Envelope stream plus a few new types, as it already does for runners.

## 2. Refactors first

These change existing code and unblock the rest. One agent does R0 before anything else starts. R1–R6 are folded into the packages that own those files.

| # | Refactor | Why | Done in |
|---|---|---|---|
| **R0** | **Interfaces and types.** Every new wire type in `protocol.rs` (the TypeScript is regenerated), the new `Action`s and `Command`s in `runners/wire.rs` (dispatching to stubs that answer `unsupported`), the traits below, `engine/turns/mod.rs` with stub methods, and the settings in `preferences.rs`. | So five agents can build against the same types from day one, and shared files are edited once, up front. | R0, alone, first |
| R1 | **Runner auth becomes a directory of members and devices.** `runners/auth.rs` keeps token `Clients` for HTTP v1, but `Identity` gains a member id, and the role comes from a `Directory`, read fresh for each command. | Device keys and per-project roles, instead of one shared secret per client. | WP2 |
| R2 | **Roles reach dispatch, and streams are filtered per member.** `authorize` becomes the role table in protocol §4.2, with the ownership rules. `Journal::subscribe` takes a filter, so a member gets only their projects' frames, and `not_found` for what they can't see. | Every command checked; nothing leaks across projects. | WP2 |
| R3 | **The hub becomes aware of other people.** It handles projects that exist only on a host (today a remote thread is dropped unless its project exists on the desktop), keeps a member directory per link, tracks presence, and resolves `by` and `loop` to names for the UI. | Joiners don't have the project locally. | WP5 |
| R4 | **The desktop can host.** While a project is shared, the local engine's sink also writes to a `Journal`, and a listener serves it, so "Tobi's Mac" can host without `muon-runner`. | Sharing from your own Mac is the common case. | WP2 |
| R5 | **`by` on everything a person did.** The owner gets a member id in shared projects, and delivered messages carry their author instead of the actor of whatever step delivered them. | Today `by` is absent both for the local user and for agents, which is ambiguous once there's more than one person. | WP3 |
| **R6** | **The loop gets a seam.** Today `runner.rs` calls the provider, runs tools with permission checks and emits events all in one place. The parts that touch the project move behind `TurnHost`, and `engine/turns/local.rs` holds today's behaviour. The loop keeps model calls, routing, compaction decisions and subagent loops. There's no change in behaviour: every existing e2e test passes unchanged, and a single-person thread's model requests are byte-identical. | A client can then run the loop against a remote host, and the host can serve remote tool calls through its own code path. | WP3, first |

### R0 contents (the contract the packages build against)

R0 has landed. The code is the reference; the signatures below match it. Where it differs from an earlier draft of this section: the tool call result is `ToolCallResult` (protocol `ToolResult` is the transcript row), a turn ends with a `TurnEnd`, `update_roster` returns a `Result`, `Session::send_blob` takes a `BlobPurpose`, `Roster` and `RosterChange` live in `chamber/mod.rs`, and the turn commands ride in `Command::Turn(TurnCommand)` under their own method names.

In `protocol.rs` (all with `#[derive(TS)]`, all optional or defaulted, so old logs replay):

- **Members:** `MemberId = String`; `Role { Viewer, Commenter, Collaborator, Approver, Admin, Owner }` (moved from `runners/auth.rs`, which re-exports it); `MemberInfo { id, label, name, color, role }`.
- **Authorship fields:** `AgentInfo.started_by: Option<MemberId>`; `UserMessage.mentions` and `MessageQueued.mentions: Vec<MemberId>`; `QuestionRequest.to: Vec<MemberId>`.
- **`Envelope.loop: Option<MemberId>`**: whose Muon called the model for this event (protocol §9.6).
- **New agent events:** `Commented`, `CommentRemoved`, `FileEdited`, `WaitingForBudget`, `TurnPaused`, `TurnResumed`, `TurnTakenOver`, `TurnWaiting`, `ScheduleRunMissed`, and `payer` on schedule events (protocol §12.5).
- **Project events:** `ProjectEvent` (protocol §12.5) and `ProjectEnvelope { seq, project_id, at, by, event }`, with `ProjectPolicy` including `turns: Members | Host` and `away_runs: Wait | Host`, and `budgets.members` for the per-person "Uses my keys" of question 12 (M2).
- **Runner and engine events:** `RunnerSummary.kind: own | shared` and `RunnerSummary.you: Option<MemberInfo>`; `EngineEvent::Presence { runner, entries }`, `EngineEvent::ProjectEvent { runner, envelope }`, `EngineEvent::Waiting { runner, project_id, device, label, role, code, expires }`, `EngineEvent::TurnOffer { runner, agent_id, turn, reason }`.
- **Snapshot:** `Snapshot.project_events: Vec<ProjectEnvelope>`.

In `runners/wire.rs`: `Action::{Comment, Shell}` beside the existing four; `Command` variants for protocol §12.6's new methods, the turn commands among them; `Frame::Project { n, envelope }`.

The turn seam, in `engine/turns/mod.rs`:

```rust
/// What the agent loop needs from the project a turn works on.
/// Local (WP3): this engine. Remote (WP4): a Chamber host.
#[async_trait]
pub trait TurnHost: Send + Sync {
    /// System prompt, tool definitions and model history; with `after`, only what's new.
    async fn context(&self, after: Option<u64>) -> Result<TurnContext>;
    /// Authorize one tool call, ask approvers if needed, run it, record it.
    async fn tool_call(&self, call: ToolCallRequest) -> Result<ToolCallResult>;
    /// Record a finished step: an assistant message or a compaction marker, with model and usage.
    async fn step(&self, step: Step) -> Result<()>;
    /// Live text and thinking, dropped once the step is recorded.
    fn stream(&self, delta: StreamDelta);
    async fn pause(&self, reason: PauseReason) -> Result<()>;
    async fn end(&self, end: TurnEnd) -> Result<()>;
}

/// How a client's remote turns reach their host. WP5 implements it on the hub's connection.
#[async_trait]
pub trait TurnLink: Send + Sync {
    async fn call(&self, cmd: TurnCommand) -> Result<Value>;
    async fn blob(&self, id: u32) -> Result<Bytes>;
    fn stream(&self, lease: &str, delta: StreamDelta);
}
```

Engine entry points, in `engine/mod.rs` (one line each; owners in brackets):

```rust
pub async fn run_turn_with(&self, agent: &str, host: Arc<dyn TurnHost>) -> Result<()>;   // [WP3] the loop, against any TurnHost
pub fn share_project(&self, project: &str, roster: Roster, policy: ProjectPolicy) -> Result<()>; // [WP3]
pub fn update_roster(&self, project: &str, change: RosterChange) -> Result<()>;            // [WP3]
pub async fn serve_turn(&self, member: &MemberId, cmd: TurnCommand) -> Result<Value>;      // [WP4] host side
pub async fn claim_remote_turn(&self, link: Arc<dyn TurnLink>, offer: TurnOffer) -> Result<()>; // [WP4] client side
```

The Chamber traits, in `chamber/mod.rs`:

```rust
/// Who a device is and what they may do. WP1 implements it; WP2 calls it.
pub trait Directory: Send + Sync {
    fn member_of(&self, device: &DeviceId) -> Option<Member>;
    fn role(&self, member: &MemberId, project: &str) -> Option<Role>;
    fn projects_of(&self, member: &MemberId) -> Vec<ProjectId>;
}

/// One authenticated, encrypted connection. WP1 implements it; WP2 and the client use it.
#[async_trait]
pub trait Session: Send {
    fn peer(&self) -> &PublicKey;          // the Ed25519 identity proven in the handshake
    fn handshake_hash(&self) -> [u8; 32];  // for the verification code
    async fn send(&mut self, message: &Message) -> Result<()>;
    async fn send_blob(&mut self, id: u32, purpose: BlobPurpose, bytes: &[u8]) -> Result<()>;
    async fn recv(&mut self) -> Result<Incoming>;  // a message or a finished blob
}
```

Settings, in `preferences.rs`:

| Key | Default | |
|---|---|---|
| `multiplayer.enabled` | `false` | Shows Share and Join, and lets the host listen. Experimental until M2 ships. |
| `multiplayer.listen` | `127.0.0.1:7391` | Where a desktop hosting a project listens (plus its Tailscale address, if it has one). |
| `multiplayer.lan` | `true` | Also listen on this Mac's local network addresses while sharing, and offer them in invites (protocol §3.2). |
| `multiplayer.relays` | `[]` | Relay URLs (M2). |
| `multiplayer.defaultFloor` | `autoEdit` | The floor for newly shared projects. |
| `multiplayer.defaultDailyBudget` | `5` | US dollars per member per day, for newly shared projects that use this Mac's keys. |
| `multiplayer.runMySchedules` | `true` | Run the scheduled threads you set up in shared projects automatically, when this Mac is on. |
| `multiplayer.keepAwake` | `true` | Hold off idle sleep (`caffeinate -i`, not the display) while a member is connected or an agent in a shared project is working. |

A project's policy (mode, floor, budgets) is shared state on the host, recorded as project events, not a setting.

R0 acceptance:
- `cargo build --workspace`, `cargo test -p muon-core`, and `pnpm exec tsc --noEmit && pnpm test` pass.
- Every new field round-trips through serde.
- Old event logs replay unchanged (`protocol.fixtures.test.ts` and an engine fixture test).

## 3. M1 work packages

M1 delivers a self-hosted host, invites, authorship, and turns on each person's account, with no live file editing. Five packages run at once after R0.

```text
                    R0 (types, traits, stubs, settings)
   ┌──────────┬───────────┬───────────────┬──────────────┐
  WP1        WP2         WP3             WP4            WP5
identity   host:       engine:         remote turns   client:
+ session  authz,      seam (R6) then  (host serve +  hub + UI
           serving     shared projects  client loop)
   │          ▲            │               ▲              ▲
   └──────────┘            └── TurnHost ───┘   TurnLink ──┘
   (WP2, WP4 and WP5 start against fakes and switch as real parts land)
```

### WP1: identity and session

The foundations: new files only, pure library code. It's the largest package by line count but the most mechanical. With a sixth agent, split it at the line below: WP1a takes identity, WP1b the session.

**Owns:**
- Identity: `chamber/keys.rs`, `chamber/invites.rs`, `chamber/members.rs`, `chamber/audit.rs`, `crates/muon-runner/src/main.rs`.
- Session: `chamber/noise.rs`, `chamber/frame.rs`, `chamber/session.rs`, `chamber/wire.rs` (the message types of protocol §12.6), `chamber/server.rs`, `chamber/client.rs`, `chamber/limits.rs`.
- Also `crates/muon-core/Cargo.toml` (the only package that adds dependencies) and `runners/http.rs` (the URL check only).

**Builds, identity:**
- Ed25519 device and host keys (with `aws-lc-rs`, already a dependency), ids and fingerprints (protocol §2.1), and domain-separated signing.
- Invites: create; encode as a link and a code; parse; verify against the host's record (§2.3, §2.4), with uses, expiry, revocation and the creator's continuing rights. `admit` is always `confirm`.
- `Members`, kept in `<data>/members.json` (mode 0600, written atomically, reread when it changes, like `clients.json`): members, devices, roles per project, the waiting room with its expiry, and unique labels. It implements `Directory`.
- Verification codes from a handshake hash (§2.5).
- `audit.jsonl`, hash-chained (§10.4).
- CLI: `muon-runner invite --project P --role R --label L [--uses N] [--expires 1d]`, `members`, `remove` and `revoke-device`. `pair` becomes "an owner invite for your own device" and prints a link.

**Builds, session:**
- Noise `XX_25519_ChaChaPoly_SHA256` with identity payloads (§3.2, §12.3), using `snow`, pinned at a version at least two weeks old.
- WebSocket: hyper's upgrade on the host, `tokio-tungstenite` (rustls, also pinned) on the client. No redirects. The `wss://` rule is shared with `runners/http.rs`: move its loopback and Tailscale check into `chamber/client.rs` and call it from both.
- Framing with JSON parts and blob chunks (§3.4), size limits and pings (§3.5).
- `chamber::client::Chamber`, which implements `runners::transport::Transport`: `hello` from `welcome`, `call`, `subscribe(after)` with `live` and `reset`, blob-based bundle calls, and the one-way `stream` message. Reconnecting is the hub's job, as today.
- Token-bucket rate limits (§10.5), as a small reusable type.

**Tests, identity** (unit tests in each module):
- Signatures: sign and verify for each purpose; a signature made for one purpose fails for another.
- Ids always match their pattern.
- Invites: an edited role, project or expiry fails; a wrong secret fails in constant time (no early exit); expired, used up and revoked invites fail; demoting or removing the creator kills the invite; a second redemption of a single-use invite fails; an `admit` other than `confirm` is refused.
- Labels that differ only in case or accents are refused.
- The waiting room expires.
- The audit chain detects a removed or edited line.
- `members.json` is 0600, survives a reopen, and holds nothing secret (only public keys and secret hashes).

**Tests, session:**
- A handshake between two in-memory ends.
- A client that expects a different host key aborts before sending message 3.
- A replayed handshake fails; a replayed, reordered or flipped transport message ends the session.
- JSON split across parts reassembles, even interleaved with blobs.
- Over-size messages close with 1009; text frames are refused.
- `ws://` to a public address is refused, and to loopback allowed.
- A server that redirects the upgrade isn't followed.
- Idle sessions ping, and close on a missing pong.

**Acceptance:**
- A localhost client and server exchange 10 000 messages and a 100 MB blob correctly.
- `muon-runner invite` prints a link that WP2's host accepts in `e2e/chamber.rs`.
- Everything is clean under `cargo clippy --workspace --all-targets`.

### WP2: the host (authorization, serving, the desktop as host)

**Owns:** `runners/auth.rs`, `runners/dispatch.rs`, `runners/wire.rs` (after R0), `runners/journal.rs`, `runners/host.rs`, `chamber/host.rs` (the session loop: welcome, redeem, waiting room, subscribe, calls, and the presence fan-out stub), `chamber/redact.rs`, `engine/hosting.rs`, and the tests `e2e/chamber.rs` and `e2e/chamber_security.rs`.

**Builds:**
- **R1 and R2:**
  - the role table and ownership rules of protocol §4.2, called from `dispatch::check` with the member from the `Directory`;
  - `not_found` for other projects;
  - the per-member journal filter, and project frames in the journal.
- **Membership commands** (`createInvite`, `admit`, `setRole`, `removeMember`, …) dispatched to WP1's `Members`, each writing a project event and an audit entry. Removing a member or revoking a device closes their sessions at once.
- **Turn commands:** after the role check (and the lease check, which WP4 does), routes `claimTurn`, `turnContext`, `step`, `toolCall`, `pauseTurn`, `endTurn`, `takeOverTurn` and the one-way `stream` to `Engine::serve_turn` (WP4). It sends `turnOffer` items to the devices the engine names.
- **Redaction** of what leaves the host for anyone but the owner (`chamber/redact.rs`): stream items and the tool results and turn context of remote turns. It covers literal secret values from the host's config plus common key formats, refusals of secret files in `readFile`, `searchCode` and `readAsset` (§4.4), and project-relative paths. WP4 calls it for turn traffic.
- **`/chamber`** beside `/v1/*` on the same listener, in `Host::serve`.
- **R4, hosting from the desktop:**
  - `Host::for_engine(engine, journal)`, so the desktop's engine can be served;
  - a `Journal` attached to the local engine's fan-out while anything is shared;
  - listening on `multiplayer.listen` only while something is shared.

**Depends on:** WP1's `Directory`, invites and `Session` through R0's traits, and WP4's `serve_turn` through its R0 stub. Starts with in-memory fakes and switches as the real parts land.

**Tests** (`e2e/chamber.rs`: a real localhost host, a scripted model, two clients):
- Both clients see the same stream, in the same order.
- A second client joins with an invite, waits, is admitted after the codes match, and sees the history.
- A dropped connection resumes without gaps or repeats.
- A member of project A never receives a frame of project B, process output included.
- First answer wins, with `answeredBy`.

**Security tests** (`e2e/chamber_security.rs`):
- Invites: forged and edited invites fail; redemptions are rate-limited; a replayed `redeem` after admission gets `invite_used_up`.
- Roles: a viewer tries every `send` command, including the turn commands; a collaborator tries every `approve`, `admin` and `shell` command; an admin grants admin or owner; anyone changes their own role; a collaborator cancels another's queued message.
- Visibility: a command naming another project's thread gets `not_found`; a client puts `by` or `loop` in a payload and it's ignored.
- Removal: a removed member's session closes within a second, and its reconnect is refused.
- Secrets: the host's provider key, printed by a scripted tool call, reaches the owner but is `[redacted]` for members; `readFile .env` is refused for a collaborator.

**Acceptance:** all of the above pass, and the HTTP v1 tests (`e2e/runners.rs`, `hostile_runner.rs`) still pass unchanged.

### WP3: the engine (the loop seam, then shared projects)

**Owns:**
- `engine/runner.rs`, `engine/emitter.rs`, `permissions.rs`;
- `engine/turns/local.rs`;
- `engine/multiplayer/` (`authorship.rs`, `fence.rs`, `roster.rs`, `floor.rs`, `budget.rs`, `mod.rs`);
- `engine/e2e/multiplayer.rs`;
- small, additive edits to `engine/mod.rs` and `engine/compaction/`.

**Builds, in this order:**

1. **R6, the seam.** Move what touches the project out of `runner.rs` into `LocalTurnHost` (`engine/turns/local.rs`):
   - building the context (system prompt, project context, tools, history);
   - running a tool call with its permission check, approvals and recording;
   - recording steps and usage, and emitting deltas.

   `run_turn_with` drives the loop against any `TurnHost`, and the normal path uses `LocalTurnHost`. Compaction and subagents go through the seam too: a compaction marker is a `step`, and `task` spawns a subagent through `tool_call` and then runs its loop against the same kind of host. This lands first, behind no flag, with no change in behaviour, so WP4 can switch from its stub early.
2. **R5:**
   - `by` set from the actor for every event a person caused, kept on queued messages, and carried to `userMessage`, `messageDelivered`, `permissionResolved` and `questionAnswered`;
   - the owner's member id in shared projects;
   - `AgentInfo.started_by`.
3. **Fenced messages.** Host-written headers with random boundaries, only when the project has more than one member (protocol §8.2). Several authors at one step become several blocks, and answers say who gave them. `LocalTurnHost::context` writes them, so remote loops receive them already fenced.
4. **The roster.** The collaborators section of the system prompt at thread start, and join, leave and role changes as notes at the next step (append-only history).
5. **The floor** (`permissions.rs`):
   - shared-input threads never run looser than the project's floor;
   - network tools count as risky there;
   - "Always allow" needs admin, and text is never an approval;
   - a tool call is shared-input when its turn's loop owner isn't the owner;
   - reads of secret-looking files ask an approver in such turns;
   - `selfApprove` defaults to off, with the owner's own turns exempt.
6. **`ask_user` with `to`**, and mentions on messages.
7. **`host`-mode budgets:**
   - usage attributed to the turn's author (subagents, compaction and titles included);
   - new turns refused and running ones paused at the limit, with `waitingForBudget`.
8. **On removal:** cancel the member's queued messages and stop turns running on their messages.

**Depends on:** R0's types and signatures. Uses `as_actor` with member ids, and needs no network.

**Tests** (`e2e/multiplayer.rs`; scripted models; in-process, with several identities):
- **The seam changes nothing:** every existing e2e test passes unchanged, and a single-member project's model requests are byte-identical to today's (snapshot).
- **Fences:**
  - the model request shows each author's fenced block, and a body containing a fake header stays inside its author's fence;
  - boundaries differ per message;
  - two steering messages from two people are both delivered, with their authors.
- **The floor:**
  - a collaborator's message in a thread whose owner mode is Auto-allow makes a non-read-only command ask, while an owner-only thread runs it;
  - `fetch` asks in a shared-input thread;
  - an approver's own turn needs a second approver, and the owner's doesn't.
- **The roster:** a roster change appears as a note, and the system prompt is unchanged.
- **`host`-mode budgets:** usage lands on the turn's author, including a subagent's; a member over budget is refused, and a running turn pauses.
- **Removal:** stops the member's running turn and cancels their queue.

**Acceptance:** all of the above pass, and every existing e2e test passes unchanged.

### WP4: remote turns (new)

Both halves of `members` mode: serving tool calls and steps on the host, and running a loop in a client against a remote host.

**Owns:**
- `engine/turns/serve.rs`, `engine/turns/remote.rs`, `engine/turns/lease.rs`, `engine/turns/offer.rs`, and `engine/turns/mod.rs` after R0 (WP3 adds its one `mod local;` line);
- edits to `engine/schedule/` (payer, waiting runs, `awayRuns`);
- `engine/e2e/remote_turns.rs`.

**Builds, host side** (`Engine::serve_turn`):
- **Offers and leases.** Offer a turn to its author's online devices; give the lease to the first `claimTurn`; check the lease on every turn command; release it after 2 minutes without the session (protocol §9.4, §9.7).
- **Context.** `claimTurn` and `turnContext` return what `LocalTurnHost::context` builds, through `chamber/redact.rs` unless the loop owner is the owner. The whole context goes as a blob; after that, only what's new.
- **Tool calls.** `toolCall` runs through `LocalTurnHost::tool_call`, with the loop owner as the actor. Before that: the tool must be in the thread's set and its input must match the schema. `callId` makes calls idempotent. The request stays open while an approver decides.
- **Steps.** `step` is checked for shape, size and known tools, then recorded through `LocalTurnHost::step` with `Envelope.loop` and the reported usage; it's idempotent by index. `stream` deltas are forwarded at most 20 a second.
- **Changes of account.** Pausing, resuming and `takeOverTurn`, with the events of protocol §12.5. The note of §9.6 is appended when a turn runs on a different account from the previous one.
- **Queued turns** whose author is offline wait at the front of the queue, can be taken over, and can be moved to the end by an approver.
- **Schedules:**
  - every schedule has a payer, who becomes whoever confirms or changes it;
  - when a schedule fires, its turn is offered to the payer;
  - with the payer offline, the run waits up to 12 hours, then is recorded as missed (several missed runs start once);
  - `awayRuns: host` runs waiting turns on the host's keys, under WP3's budgets.
- **Leaving and removal:** turns pause when their loop owner leaves; for a removed member, WP3 stops them.

**Builds, client side** (`Engine::claim_remote_turn`):
- `RemoteTurnHost`, which implements `TurnHost` over a `TurnLink`. The loop is WP3's `run_turn_with`, unchanged, using the client's own providers, keys, smart-models profile, routing, compaction settings and spending limits.
- **Claiming offers:** automatic for the client's own messages, and for schedules it holds a local record of (the record is written when its person creates or confirms a schedule, and `multiplayer.runMySchedules` turns it off). Any other offer is surfaced to the UI to ask.
- **What the model is offered:** only the host's tool definitions plus provider-side tools; never a local tool, the person's own MCP servers or their skills (protocol §9.5).
- **Provider state** (thinking signatures, reasoning items) is dropped from steps whose `loop` is someone else (protocol §9.10).
- **Before each model call:** the person's own spending limit, and the context size against the model's window. When the limit is reached, `pauseTurn { reason: "budget" }`.
- **If the host drops:** hold the lease for 2 minutes and retry, since retries are safe; then stop.

**Depends on:**
- R0's `TurnHost` and `TurnLink`;
- WP3's `LocalTurnHost` and `run_turn_with`. Until R6 lands, work against R0's stub and a minimal loop in the tests;
- WP2 to route commands, and WP5 for the real `TurnLink`. Its own tests connect two engines in one process with an in-memory `TurnLink`.

**Tests** (`e2e/remote_turns.rs`: a host engine and one or two client engines in one process, each with its own scripted provider):
- **Keys never cross:**
  - a collaborator's turn runs on the client's scripted model, and the host's scripted provider receives zero requests;
  - no message from client to host contains the client's provider key or headers;
  - a host secret printed by a tool is `[redacted]` in what the client's model receives.
- **The transcript:** tool calls run in the host's worktree, and the host's transcript has the same events as a local turn would, plus `loop`.
- **Tool calls are authorized every time:**
  - a tool call that needs an approver waits, then runs or returns `denied`;
  - a tool not in the set fails;
  - a replayed `callId` runs once;
  - a call from a session without the lease gets `no_lease`;
  - `.env` asks an approver.
- **Steering:** a message from another member arrives fenced in the loop owner's next context.
- **Pause and takeover:**
  - dropping the client's session pauses the turn after the lease time (paused clock);
  - the loop owner resumes from a second device;
  - another member takes over, and later steps run on their scripted model and carry their `loop`;
  - the note at the change of account is in the next request;
  - nothing ever falls back to the host's provider.
- **Models and history:**
  - a subagent's loop runs on the client, and smart-model tiers come from the client's profile;
  - compaction triggers at the client model's window, and the next turn, by someone on a different provider, reads the marker;
  - Ana's Anthropic thinking signature is absent from Sam's Anthropic request.
- **Budget:** a client over its own limit pauses the turn with `budget`.
- **Queue:** a queued turn of an offline author waits, and can be taken over or moved to the end by an approver.
- **Schedules:**
  - a schedule fires with the payer online, is offered and claimed;
  - with the payer offline it waits, and runs when they reconnect within 12 hours, or is missed after;
  - with `awayRuns: host` it runs on the host's provider, under the budget;
  - an offer for a schedule the client has no record of isn't claimed automatically.

**Acceptance:** all of the above pass. A two-machine run over a real localhost Chamber session (WP1 and WP2 in place) runs a collaborator's turn end to end.

### WP5: the client (hub and UI)

**Owns:**
- the hub: `runners/hub.rs`, `runners/connection.rs`, `runners/registry.rs`, `runners/mirror.rs`;
- additive edits to `src-tauri/src/commands.rs`, `src/lib/api.ts` and `src/store/agents.ts` (project events, `by`, `loop`);
- `src/features/multiplayer/`;
- small edits to the transcript rows in `src/features/chat/`, and to panel registration in `src/features/workspace/` (`panels.ts`, `panels/registry.ts`, `panel-icons.ts`, `STANDALONE_KINDS`);
- `e2e/hostile_host.rs`.

**Builds:**
- **R3:**
  - a shared host is a runner of kind `shared`, connected with WP1's `Chamber` transport;
  - its projects come from the host, with no local project needed;
  - the member directory and `you` for each link;
  - project events in the snapshot and the reducer;
  - the pinned host key and the accepted name stored in `runners.list`, and the device key in `config.json`.
- **`TurnLink`** on the hub's connection. `turnOffer` items go to `Engine::claim_remote_turn` (WP4). Offers that need asking go to the UI, as do paused turns.
- **Tauri commands and `api.ts` wrappers:** `parse_invite`, `join_project`, `leave_project`, `share_project` (with the turn mode), `create_invite`, `list_members`, `admit`, `deny`, `set_role`, `remove_member`, `revoke_invite`, `take_over_turn`, `claim_offer`, `move_queued_to_end`, and `set_away_runs`.
- **UI from `ux.md` §2–5, §7, §9–12 and §14:**
  - the computer indicator everywhere;
  - the share dialog with "Turns use", the join sheet, the waiting room, and letting people in;
  - authorship in transcript rows and pending messages; a small avatar on each turn that ran in someone else's Muon, and "Ran in Ana's Muon" in its stats card;
  - the composer's own-account hints, and the no-provider state;
  - paused turns with Resume and "Continue on my account", queued turns waiting for their author, and schedule payers and waiting runs;
  - the members panel, leaving and removing, and the offline state.

  Pure logic lives in `.ts` files with vitest tests next to them. Components stay thin, and `.tsx` files export components only.

**Depends on:** R0's types, WP1's `Chamber` transport (with a fake transport until it lands), WP4's client entry point (stubbed by R0), and WP2 for the e2e path.

**Tests:**
- **Vitest,** for the pure modules:
  - who's shown as author, and "You" versus a name;
  - the computer label in each state, and whose account ran a turn;
  - which paused-turn actions a role sees (Resume for the loop owner, Continue for others who can send);
  - invite parsing for display, the role lines, and which controls a role sees.
- **`e2e/hostile_host.rs`:**
  - a host sends ids with `../` or absolute paths, oversize frames, refs outside `refs/muon/shared/<host>/`, a changed host key, or a rename, and the client ignores, refuses or asks as the protocol says;
  - turn offers nobody asked for aren't claimed automatically;
  - a turn context larger than the model's window is refused before any model call;
  - a tool result naming a local path runs nothing locally.

**Acceptance:** all tests pass, and the running app is checked by hand with two app instances (separate `HOME`s, each with its own provider) and a `muon-runner`:
- share, join with the code, and see each other's messages attributed;
- a collaborator's turn uses their own key: the host's usage stays flat, and their Muon shows the spend;
- approvals are enabled only for approvers;
- quit the collaborator's app mid-turn, see it paused, and continue it from the other instance;
- remove a member, and go offline.

If something can't be checked in the running app, the report says so. With a sixth agent available, split WP5 into WP5a (Rust: hub, connection, registry, mirror, `TurnLink`, commands, hostile-host tests) and WP5b (TypeScript: `api.ts`, the reducer, `src/features/multiplayer/`, transcript rows).

### File ownership at a glance

| File | Owner in M1 |
|---|---|
| `protocol.rs`, `preferences.rs`, `chamber/mod.rs`, `engine/turns/mod.rs` | R0, then additive edits by anyone (`turns/mod.rs`: WP4) |
| `Cargo.toml` (muon-core) | WP1 |
| `chamber/keys.rs`, `invites.rs`, `members.rs`, `audit.rs`, `noise.rs`, `frame.rs`, `session.rs`, `wire.rs`, `server.rs`, `client.rs`, `limits.rs`, `muon-runner/src/main.rs`, `runners/http.rs` (the URL check only) | WP1 |
| `runners/auth.rs`, `dispatch.rs`, `wire.rs`, `journal.rs`, `host.rs`, `chamber/host.rs`, `chamber/redact.rs`, `engine/hosting.rs` | WP2 |
| `engine/runner.rs`, `engine/emitter.rs`, `permissions.rs`, `engine/turns/local.rs`, `engine/multiplayer/*`, `engine/compaction/*` (seam edits) | WP3 |
| `engine/turns/serve.rs`, `remote.rs`, `lease.rs`, `offer.rs`, `engine/schedule/*` | WP4 |
| `runners/hub.rs`, `connection.rs`, `registry.rs`, `mirror.rs`, `src-tauri/src/commands.rs`, `src/lib/api.ts`, `src/store/agents.ts`, `src/features/multiplayer/*` | WP5 |

No file has two owners. `engine/mod.rs` takes only the one-line entry points R0 declares; each owner fills in its own bodies in its own files.

### With fewer or more agents

| Agents | Split |
|---|---|
| 6 | WP1a (identity), WP1b (session), WP2, WP3, WP4, WP5. Or split WP5 into 5a and 5b instead. |
| 5 | As above: WP1–WP5. |
| 4 | WP1, WP2, WP3 with WP4 (one agent owns the whole engine side, which also removes the R6 handoff), WP5. |
| 3 | WP1 with WP2 (all of `chamber/` and the host), WP3 with WP4 (the engine), WP5 (the client). |

Each grouping merges packages that sit next to each other in the dependency graph, so file ownership stays disjoint.

## 4. Milestones

### M1: a self-hosted host, invites, authorship, and turns on each person's account

Scope: R0 and WP1–WP5.
- Hosts are `muon-runner` or a desktop, reached over Tailscale, an SSH tunnel or a TLS proxy. There's no relay yet.
- `members` mode is the default for a desktop, and `host` mode, with budgets, for a runner.
- No presence, no comments, and no file editing by people.

Security can't wait for M2. M1 already enforces roles, the floor, redaction and per-call authorization of remote tool calls on the host, and only approvers get approval buttons. M2 adds the full approvals experience.

Exit criteria:
- Two people on two machines share a project on a third machine, or on one person's Mac, with invites, the waiting room and the verification code.
- Each person's turns run on their own keys. The host's provider is never called for a member's turn in `members` mode.
- A turn whose person goes offline pauses, can be resumed by them, and can be taken over by someone else on their own account.
- Every message, answer and change shows who did it, in the app and in what the model sees.
- Every test in §3 passes, including every security test in protocol §10.8 that M1 covers.
- Everything is behind `multiplayer.enabled`, off by default. (Since setup below: it turns on when someone shares or joins.)

### M2: presence, approvals, and reaching home machines

- **Presence** (protocol §7, ux §6): host fan-out and expiry in `chamber/presence.rs`, and the UI in `src/features/multiplayer/presence*`.
- **The approvals experience** (ux §8): whose turn it is, Needs you routing, notifications, the second-approver rule, and the shared-input notice.
- **Mentions and addressed questions** in the composer and notifications. **Comments** (the `comments` capability).
- **Usage** in the members panel (reported usage in `members` mode; budgets in `host` mode), and **Activity** (the audit log view).
- **The owner pays for particular people** in `members` mode (question 12): a per-person "Uses my keys" switch with a daily budget in the members panel (`budgets.members[m].usesHostKeys`, `daily`). Their turns run on the host's keys under WP3's `host`-mode budgets; the engine picks the mode per turn author, not per project.
- **`muon-relay`** (protocol §3.7, §12.9): a new crate, plus relay support in WP1's client and in the host, and `multiplayer.relays`. Self-hosted only; Muon runs no public relay.
- **Git fetch for members** (the `git` capability) into `refs/muon/shared/<host>/…`.
- **Extension API:** read-only `members` and presence for extension panels.
- **On when used.** Rather than on by default, `multiplayer.enabled` turns on when someone shares or joins (Setup, below), so Muon stays single-player for everyone else.

These split across four agents: presence (host and UI); approvals and mentions (engine and UI); the relay (new crate and client); comments and usage (engine, host and UI).

### Easier setup (2026-12-06)

- **Sharing presets** (`contributes.sharingPresets`, bundled `muon.sharing`): the share dialog starts with a short list of ways to share; Adjust shows the fields (ux §3).
- **Team profiles** (`contributes.teams`): an organization's relays (merged into registration and invites), servers with their host keys (for Join's directory), presets shown first and defaults for new shares. `Engine::teams()` / `listTeams` is the one way in.
- **Managed settings** for IT: a root-owned `managed.json` that sets and locks settings and installs extensions; it can't add secrets.
- Alongside: `muon://join` links, the first-share reachability check, turning multiplayer on when someone shares or joins, and the team server's project directory in Join.
- Guide: `teams.md`; example: `docs/examples/team-extension/`.

### Setup: joining and sharing without reading the docs

Done after M2, beside teams.md's presets, team profiles and managed settings:

- **`muon://join#…` links open Muon** (`RunEvent::Opened` on macOS, the scheme in `src-tauri/Info.plist`; no plugin), also when it wasn't running, with the join sheet filled in. Only `muon://join` with a valid signature is taken; nothing joins until Join is clicked.
- **Multiplayer turns on by itself.** Share and Join a project… are always offered; confirming either turns `multiplayer.enabled` on. A managed lock keeps it off and hides both.
- **A first-share check** (`check_reachability`): Tailscale, each relay tried with a real registration under a throwaway key, and the local network, in a line with one fix (ux §3).
- **A team's directory in Join** (protocol §2.9): `listJoinable` and `requestJoin`, policy `discoverable` and `description`, team invites (`muon-runner team-invite`), and `muon-runner serve --listed`. A team's server key is pinned before the first connection.

Left for later: a desktop host's window shows requests for a project, not requests to join the host itself (a runner's owner admits those with `muon-runner admit`); the role someone asking gets is always Viewer; and Linux and Windows need the scheme registered by their installers.

### Company sign-in (2026-12-06)

People at a company get into their team's server with the company's identity provider, without invites or codes (`sso.md`, protocol §2.10, ux §4a). One agent, in this order, so the runners agent's work in `muon-runner` and `runners/` lands first:

1. **Design:** `sso.md`, protocol §2.10 and the wire rows, ux §4a.
2. **Self-contained modules, `chamber/sso/`:** the server config from `multiplayer.sso`; discovery and a JWKS cache that refetches on an unknown `kid` (at most once a minute); ID token verification with `jsonwebtoken` (RS256, ES256; `iss`, `aud`, `azp`, `exp`, `iat`, nonce); the token endpoint (code and refresh grants); rules (who may sign in, what each person may open, reconciling after a check); the client's PKCE flow with a loopback listener and `state`; a fake issuer for tests (discovery, JWKS, authorize, token, signing keys it can rotate, people it can stop vouching for).
3. **The host:** `chamber/host/sso.rs`: `signIn`, `signOut`, instant joins from `requestJoin`, `listJoinable` with `role`, checks on connect and every `recheckMinutes`, deprovisioning, lapsed device sign-ins; the member book's SSO link (`members.json`), refresh tokens and the client secret in `config.json`; `multiplayer.sso` in `preferences.rs`; `JoinableProject.role` and `TeamInfo.sso` in `protocol.rs`.
4. **`muon-runner sso test`** and **`sso set-secret`**, once `up` and runner profiles are in.
5. **The client:** the team profile's `sso` block (`extensions/sharing.rs`), `ChamberConnector::sign_in`, `Hub::sign_in` and `sign_out`, Tauri commands and `api.ts`.
6. **The UI:** the sign-in row on the start page and in Join, the team section in the sidebar with Open and Ask to join, signed-in state and Sign out in Settings → Multiplayer; state in pure `.ts` with vitest.

Tests, with no live provider: verification failures (bad signature, wrong `aud`, wrong `iss`, expired, wrong nonce, disallowed domain, `alg: none`, HMAC), key rotation, rule mapping and reconciling, PKCE and `state` on the client, and an end-to-end run (`engine/e2e/sso.rs`) where a desktop signs in against the fake issuer, the host enrolls its key, it lists and opens a project at once, and the issuer stops vouching and the next check removes it.

Left for later: SCIM, GitHub organizations, Google groups, an inline team profile in `managed.json` (`sso.md` §10).

### M3: live editing, if needed

- An editor for people in the code view, with leases, checked saves, follow mode and the three-way compare (protocol §6.2, ux §13). Agents work around leased files.
- Then decide on `edit.yjs` (protocol §6.3) based on real use: build it only if people regularly want to type in the same file at once, or co-write long documents while an agent edits them. The numbers to watch: how often a lease is refused because someone else holds it, and how often a save hits `stale`.

### M4: hosted servers

- The split between control plane and sandbox, with an exec protocol between them (protocol §11.1). In `members` mode, the control plane only authorizes and runs tool calls.
- A gateway, tenancy, resource limits and abuse handling (§11.2–11.4).
- Accounts mapped to members, and billing.
- Lent keys for `host` mode (`keys.lend`, protocol §9.12), as Chamber 0.2.

## 5. What happens to HTTP v1

Runner HTTP v1 (`remote-runners.md` §5) keeps working through M1 and M2, beside `/chamber` on the same port. Once Chamber has carried single-user runners for one release without regressions:
- the desktop connects to runners over Chamber only;
- `pair` issues an owner invite;
- `/v1/*` is removed a release later.

`remote-runners.md` gets a pointer to this folder when M1 lands.

## 6. Open questions

### Answered, provisionally

The coordinator's provisional answers, built into the protocol and UX documents. Each can still change before the work it affects starts.

| # | Question | Provisional answer |
|---|---|---|
| 1 | The protocol's name | **Chamber.** |
| 2 | Should Muon run a public relay? | **Not yet.** Only the self-hostable `muon-relay` (M2). |
| 3 | Default role for invites | **Viewer.** |
| 4 | Is the waiting room mandatory? | **Always on.** `admit` is always `confirm` in 0.1; the share dialog has no option to skip it. |
| 5 | Sharing from the desktop in M1? | **Yes.** R4 is in WP2. |
| 6 | May approvers answer prompts from their own turns? | **No, by default** (`selfApprove: false`). The owner's own turns are exempt. |
| 7 | Transcript copies on members' devices | **None by default** (`keepCopies: false`). |
| 8 | License for the spec | **Permissive, to be decided** (for example CC BY 4.0 for the documents, and Apache-2.0 or MIT for reference code). |
| 9 | Private threads | **None in 0.1.** |
| 10 | Accounts | **Keypairs only until M4**, except company sign-in (`sso.md`): a host may map its company provider's subjects to members. |
| 11 | The terminal in shared projects | **Owner only.** Admins only on sandboxed hosts. |

**Decided by you:** whose key pays. When sharing from a desktop, each person's turns run on their own keys and budget, with tools on the host (`members` mode). Runners and hosted servers use the host's keys, with per-member and per-project budgets (`host` mode, suggested $5 per person per day). Lent keys are a 0.2 option for `host` mode.

### Answered, from the last revision

| # | Question | Answer |
|---|---|---|
| 12 | Can the owner pay for particular people in a `members`-mode project? | **Yes, in M2.** A per-person "Uses my keys" switch with a daily budget, in the members panel. The types are in place from R0: `ProjectPolicy.budgets.members[m] = { usesHostKeys, daily }`. M1 doesn't build it. |
| 13 | Is the composer's note enough when steering someone else's turn? | **Yes, as designed.** Steering runs on the loop owner's account; the composer says so and offers Queue. |
| 14 | Missed scheduled runs | **Yes, as designed.** A run waits up to 12 hours for its payer, then is recorded as missed; several missed runs of one schedule start once. |
| 15 | Mark other people's turns more visibly? | **Yes.** Each turn that ran in someone else's Muon shows their small avatar at its start, not only on hover (`ux.md` §7). |
| 16 | Leave the person's own instructions, MCP servers and skills out of shared turns? | **Yes.** Shared turns use only the project's setup in 0.1. |
| 17 | Keep provider state across a change of account? | **Not tested yet.** For M1, the client drops thinking signatures and other provider state from steps another person's Muon ran, as designed (WP4). The test below is for later. |

### Company sign-in

| # | Question | Answer for now |
|---|---|---|
| 18 | Should the host or the client redeem the authorization code? | **The host** (`sso.md` §3.2): confidential clients work with the secret only on the server, devices hold no provider tokens, and the host can re-check people with a refresh token. The nonce is bound to the session either way. |
| 19 | Loopback redirect or `muon://`? | **Loopback** (`sso.md` §3.1). |
| 20 | Are rules memberships or entitlements? | **Entitlements:** a rule lets someone open a project at once; it doesn't put it in their sidebar until they do. |
| 21 | What about an outage at the provider? | **Access stays** until the device's sign-in lapses (`sessionHours`); removals take effect at the first check that reaches the provider. |
| 22 | Each provider's loopback handling | **To check against real tenants:** whether Okta needs a fixed port (`redirectPort`), and that Entra takes `http://127.0.0.1/callback` under Mobile and desktop applications. No automated test can, since tests use the fake issuer. |

**Question 17, the test to run.** It needs two Anthropic accounts in different organizations (A and B) and live calls, so no automated test does it. For each model a shared thread is likely to run on (at least Claude Opus 5.5 and Claude Sonnet 5.5):

1. With A's key, send a request with adaptive thinking (`display: "summarized"`) and one tool, and a prompt that makes the model call it. Keep the whole assistant reply: its `thinking` block with its `signature`, and the `tool_use`.
2. With B's key, send the same `system`, `tools` and messages, plus a user message with the `tool_result`, and the header `anthropic-beta: thinking-binding-controls-2026-08-01`. This is a takeover in the middle of a turn.
3. Read `input_transformations` in B's response. `[]`: B's request kept A's block, so signed thinking works across accounts on that model. An entry with `reason: "organization_binding_mismatch"`: the API dropped A's block, which is what Anthropic documents for Claude Sonnet 5.5, Claude Haiku 5.5 and Claude Fable/Mythos 5.2 blocks. A 400: the block is refused, and the client must drop it.
4. Repeat with the thinking block in an earlier, finished turn and a new user message (a takeover at the start of the next turn).

What to do with the answer: if a model keeps the block in step 3, the WP4 client may keep provider state for the same provider and model across accounts on that model (the prompt cache still starts over). Otherwise keep dropping it. Either way, dropping must happen the same way on every request the client sends, because a history that changes between requests fails Anthropic's history-editing check for the thinking blocks after the change.
