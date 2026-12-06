# Multiplayer: implementation plan

How to build Chamber 0.1 ([`protocol.md`](protocol.md)) and its experience ([`ux.md`](ux.md)) in Muon, in milestones, with work that several agents can do at once without editing the same files.

Read `CLAUDE.md` ("Working with several agents") first: each package owns its files; shared files take only small additive changes, re-read right before editing; `cargo build --workspace` stays green after every step; each agent uses its own `CARGO_TARGET_DIR`; `rustfmt` only on touched files.

## 1. Where things live

Multiplayer is core, not an extension: it is identity, permissions, the engine loop and the host itself, which `CLAUDE.md` keeps in core. What extensions get is read access to it (M2): a `members` API so extension panels can show who's here, and later a contribution point for hosted-server directories.

New code:

| Path | What |
|---|---|
| `crates/muon-core/src/chamber/` | The protocol: keys, invites, members, audit log, the Noise session, framing, the WebSocket server and client, rate limits, redaction |
| `crates/muon-core/src/engine/multiplayer/` | What the engine does differently in shared projects: fenced authorship, roster notes, the permission floor, budgets |
| `crates/muon-core/src/engine/e2e/multiplayer.rs`, `e2e/chamber.rs`, `e2e/chamber_security.rs`, `e2e/hostile_host.rs` | End-to-end tests |
| `src/features/multiplayer/` | Share and join dialogs, waiting room, members panel, computer indicator, authorship in transcripts |
| `crates/muon-relay/` (M2) | The self-hostable relay binary |

The UI never speaks Chamber. The Rust hub does, and hands the UI the same Envelope stream plus a few new types, as runners do today.

## 2. Refactors first

These change existing code and unblock the rest. R0 is done by one agent before anything else starts; R1–R5 are folded into the packages that own those files.

| # | Refactor | Why | Done in |
|---|---|---|---|
| **R0** | **Interfaces and types.** Add every new wire type to `protocol.rs` (and regenerate `protocol.generated.ts`), the new `Action`s and `Command`s in `runners/wire.rs` (dispatching to a stub that answers `unsupported`), the traits below, and the settings in `preferences.rs`. | So five agents can work against the same types from day one, and shared files are edited once, up front. | R0, alone, first |
| R1 | **Runner auth becomes a directory of members and devices.** `runners/auth.rs` keeps token `Clients` for HTTP v1, but `Identity` gains a member id, and the role comes from a `Directory`, read fresh per command. | Device keys and per-project roles instead of one shared secret per client. | WP3 |
| R2 | **Roles into dispatch, and per-member streams.** `authorize` becomes the role table in protocol §4.2 with ownership rules; `Journal::subscribe` takes a filter so a member gets only their projects' frames; `not_found` for what they can't see. | Every command checked; nothing leaks across projects. | WP3 |
| R3 | **The hub becomes aware of other people.** Projects that exist only on a host (today a remote thread is dropped unless its project exists on the desktop); a member directory per link; presence; resolving `by` to names for the UI. | Joiners don't have the project locally. | WP5 |
| R4 | **The desktop can host.** The local engine's sink also writes a `Journal` while a project is shared, and a listener serves it, so "Tobi's Mac" can host without `muon-runner`. | The most common case is sharing from your own Mac. | WP3 |
| R5 | **`by` on everything a person did.** The owner gets a member id in shared projects; delivered messages carry their author, not the actor of whatever step delivered them. | Today `by` is absent for the local user and for agents alike, which is ambiguous with more than one person. | WP4 |

### R0 contents (the contract the packages build against)

In `protocol.rs` (all with `#[derive(TS)]`, all optional or defaulted so old logs replay):

- `MemberId = String`; `Role { Viewer, Commenter, Collaborator, Approver, Admin, Owner }` (moved from `runners/auth.rs`, which re-exports it); `MemberInfo { id, label, name, color, role }`.
- `AgentInfo.started_by: Option<MemberId>`; `UserMessage.mentions` and `MessageQueued.mentions: Vec<MemberId>`; `QuestionRequest.to: Vec<MemberId>`.
- `AgentEvent::Commented`, `CommentRemoved`, `FileEdited`, `WaitingForBudget` (protocol §12.5).
- `ProjectEvent` (protocol §12.5) and `ProjectEnvelope { seq, project_id, at, by, event }`.
- `RunnerSummary.kind: own | shared` and `RunnerSummary.you: Option<MemberInfo>`.
- `EngineEvent::Presence { runner, entries }`, `EngineEvent::ProjectEvent { runner, envelope }`, `EngineEvent::Waiting { runner, device, label, role, code }`.
- `Snapshot.project_events: Vec<ProjectEnvelope>`.

In `runners/wire.rs`: `Action::{Comment, Shell}` beside the existing four; `Command` variants for protocol §12.6's new methods; `Frame::Project { n, envelope }`.

Traits, in `chamber/mod.rs` (declared only once the stubs compile):

```rust
/// Who a device is and what they may do. WP1 implements it; WP3 calls it.
pub trait Directory: Send + Sync {
    fn member_of(&self, device: &DeviceId) -> Option<Member>;
    fn role(&self, member: &MemberId, project: &str) -> Option<Role>;
    fn projects_of(&self, member: &MemberId) -> Vec<ProjectId>;
}

/// One authenticated, encrypted connection. WP2 implements it; WP3 and the client use it.
#[async_trait]
pub trait Session: Send {
    fn peer(&self) -> &PublicKey;          // the Ed25519 identity proven in the handshake
    fn handshake_hash(&self) -> [u8; 32];  // for the verification code
    async fn send(&mut self, message: &Message) -> Result<()>;
    async fn send_blob(&mut self, blob: u32, bytes: &[u8]) -> Result<()>;
    async fn recv(&mut self) -> Result<Incoming>;  // a message or a finished blob
}
```

Engine hooks, in `engine/mod.rs` (one line each, implemented by WP4):

```rust
pub fn share_project(&self, project: &str, roster: Roster) -> Result<()>;  // turns on §8 behaviour
pub fn update_roster(&self, project: &str, change: RosterChange);          // joined, left, role
```

Settings, in `preferences.rs`:

| Key | Default | |
|---|---|---|
| `multiplayer.enabled` | `false` | Shows Share and Join; lets the host listen. Experimental until M2 ships. |
| `multiplayer.listen` | `127.0.0.1:7391` | Where a desktop hosting a project listens (plus its Tailscale address, if it has one). |
| `multiplayer.relays` | `[]` | Relay URLs (M2). |
| `multiplayer.defaultFloor` | `autoEdit` | The floor for newly shared projects. |
| `multiplayer.defaultDailyBudget` | `5` | US dollars per member per day for newly shared projects. |
| `multiplayer.keepAwake` | `true` | Keep the Mac awake while a shared project has running agents. |

Per-project policy itself is shared state on the host (project events), not a setting.

R0 acceptance: `cargo build --workspace`, `cargo test -p muon-core`, `pnpm exec tsc --noEmit && pnpm test` pass; every new field round-trips through serde; old event logs replay unchanged (`protocol.fixtures.test.ts` and an engine fixture test).

## 3. M1 work packages

M1 is a self-hosted host, invites and authorship, with no live file editing. Five packages run at once after R0.

```text
             R0 (types, traits, settings)
   ┌────────┬────────┬────────┬────────┐
  WP1      WP2      WP4      WP5
identity  session  engine   client+UI
   └───┬────┘
      WP3 (host: authorization, serving)   starts at once against fakes of WP1/WP2
```

### WP1: identity, invites, members, audit

**Owns:** `chamber/keys.rs`, `chamber/invites.rs`, `chamber/members.rs`, `chamber/audit.rs`, `crates/muon-runner/src/main.rs`.

**Builds:**
- Ed25519 device and host keys (with `aws-lc-rs`, already a dependency), ids and fingerprints (protocol §2.1), domain-separated signing.
- Invites: create, encode as link and code, parse, verify against the host's record (§2.3, §2.4), with uses, expiry, revocation and the creator's continuing rights.
- `Members`: `<data>/members.json` (mode 0600, atomic writes, reread when it changes, like `clients.json`): members, devices, roles per project, the waiting room with its expiry, unique labels. Implements `Directory`.
- Verification codes from a handshake hash (§2.5).
- `audit.jsonl`, hash-chained (§10.4).
- `muon-runner invite --project P --role R --label L [--uses N] [--expires 1d]`, `members`, `remove`, `revoke-device`; `pair` becomes "an owner invite for your own device", printing a link.

**Depends on:** R0 types only.

**Tests (unit, in each module):** sign and verify with each purpose, and a signature for one purpose fails for another; ids always match their pattern; an edited role, project or expiry fails; a wrong secret fails in constant time (no early exit); expired, used up, revoked; the creator demoted or removed kills the invite; two labels differing only in case or accents are refused; a second redemption of a single-use invite fails; the waiting room expires; the audit chain detects a removed or edited line; `members.json` is 0600 and survives a reopen; nothing secret is in `members.json` (only public keys and secret hashes).

**Acceptance:** all of the above pass; `muon-runner invite` prints a link that WP3's host accepts in `e2e/chamber.rs`.

### WP2: the session layer

**Owns:** `chamber/noise.rs`, `chamber/frame.rs`, `chamber/session.rs`, `chamber/wire.rs` (the message types of protocol §12.6), `chamber/server.rs` (WebSocket upgrade on the runner's hyper server), `chamber/client.rs` (connecting, and the `Transport` impl the hub uses), `chamber/limits.rs`, and `crates/muon-core/Cargo.toml` (the only package adding dependencies).

**Builds:**
- Noise `XX_25519_ChaChaPoly_SHA256` with identity payloads (§3.2, §12.3): `snow`, pinned at a version at least two weeks old.
- WebSocket over hyper's upgrade on the host and `tokio-tungstenite` (rustls) on the client, also pinned; no redirects; the `wss://` rule shared with `runners/http.rs` (move its loopback and Tailscale check into `chamber/client.rs` and call it from both).
- Framing with JSON parts and blob chunks (§3.4), size limits, pings (§3.5).
- `chamber::client::Chamber`, implementing `runners::transport::Transport`: `hello` from `welcome`, `call`, `subscribe(after)` with `live` and `reset`, and the blob-based bundle calls. Reconnects are the hub's job, as today.
- Token-bucket rate limits (§10.5) as a small reusable type.

**Depends on:** R0's `Session` trait and message types.

**Tests:** a handshake between two in-memory ends; a client that expects a different host key aborts before sending message 3; a replayed handshake fails; a replayed, reordered or flipped transport message ends the session; JSON split across parts reassembles, interleaved with blobs; over-size messages close with 1009; text frames are refused; `ws://` to a public address is refused, to loopback allowed; a server that redirects the upgrade isn't followed; idle sessions ping and close on a missing pong. Benchmarks are not required.

**Acceptance:** a localhost client and server exchange 10 000 messages and a 100 MB blob correctly; all tests pass under `cargo clippy --workspace --all-targets`.

### WP3: the host (authorization, serving, the desktop as host)

**Owns:** `runners/auth.rs`, `runners/dispatch.rs`, `runners/wire.rs` (after R0), `runners/journal.rs`, `runners/host.rs`, `chamber/host.rs` (the session loop: welcome, redeem, waiting room, subscribe, calls, presence fan-out stub), `chamber/redact.rs`, `engine/hosting.rs`, and the tests `e2e/chamber.rs` and `e2e/chamber_security.rs`.

**Builds:**
- R1 and R2: the role table and ownership rules of protocol §4.2, called from `dispatch::check` with the member from the `Directory`; `not_found` for other projects; the per-member journal filter; project frames in the journal.
- Membership commands (`createInvite`, `admit`, `setRole`, `removeMember`, …) dispatched to WP1's `Members`, each writing a project event and an audit entry. Removing or revoking closes sessions at once.
- Redaction of outgoing items for non-owners: literal secret values from the host's config, plus common key formats; secret-file refusals in `readFile`, `searchCode` and `readAsset` (§4.4); project-relative paths.
- `/chamber` beside `/v1/*` on the same listener in `Host::serve`.
- R4: hosting from the desktop: `Host::for_engine(engine, journal)` so the desktop's engine can be served; a `Journal` attached to the local engine's fan-out while anything is shared; listening on `multiplayer.listen` only while something is shared.

**Depends on:** WP1's `Directory` and invites, WP2's `Session` and server, through R0's traits. Starts with in-memory fakes of both; switches as they land.

**Tests (`e2e/chamber.rs`, real localhost host, scripted model, two clients):** both clients see the same stream with the same order; the second client joins with an invite, waits, is admitted after the code matches, and sees history; a dropped connection resumes without gaps or repeats; a member of project A never receives a frame of project B, including process output; first-answer-wins with `answeredBy`.

**Security tests (`e2e/chamber_security.rs`):** forged and edited invites; redeem rate limits; a viewer tries every `send` command; a collaborator tries every `approve`, `admin` and `shell` command; an admin grants admin or owner; anyone changes their own role; a collaborator cancels another's queued message; a command naming another project's thread gets `not_found`; a client puts `by` in a payload and it's ignored; a removed member's session is closed within a second and its reconnect refused; the host's provider key printed by a scripted tool call reaches the owner but is `[redacted]` for members; `readFile .env` is refused for a collaborator; a replayed `redeem` after admission gets `invite_used_up`.

**Acceptance:** all pass; HTTP v1 tests (`e2e/runners.rs`, `hostile_runner.rs`) still pass unchanged.

### WP4: the engine in shared projects

**Owns:** `engine/multiplayer/` (`authorship.rs`, `fence.rs`, `roster.rs`, `floor.rs`, `budget.rs`, `mod.rs`), `engine/e2e/multiplayer.rs`, and small, additive edits to `engine/runner.rs`, `engine/emitter.rs`, `engine/mod.rs` and `permissions.rs`.

**Builds:**
- R5: `by` set from the actor for every person-caused event, kept on queued messages and carried to `userMessage`, `messageDelivered`, `permissionResolved`, `questionAnswered`; the owner's member id in shared projects; `AgentInfo.started_by`.
- Fenced messages with host-written headers and random boundaries, only when the project has more than one member (protocol §8.2); several authors at one step as several blocks; answers with who gave them.
- Roster: the collaborators section of the system prompt at thread start; join, leave and role changes as notes at the next step (append-only history).
- The floor: shared-input threads never run looser than the project's floor; network tools count as risky there; "Always allow" needs admin; text is never an approval.
- `ask_user` with `to`; mentions on messages.
- Budgets: usage attributed to the turn's author (subagents, compaction, titles included); refusing new turns and pausing running ones at the limit, with `waitingForBudget`.
- On removal: cancel the member's queued messages; stop turns running on their messages.

**Depends on:** R0's types and `share_project` and `update_roster` signatures. Uses `as_actor` with member ids; needs no network.

**Tests (`e2e/multiplayer.rs`, scripted models, in-process with several identities):** the model request shows each author's fenced block, and a body containing a fake header stays inside its author's fence; boundaries differ per message; a single-member project's requests are byte-identical to today's (snapshot); a collaborator's message in a thread whose owner mode is Auto-allow makes a non-read-only command ask, while an owner-only thread runs it; `fetch` asks in a shared-input thread; a roster change appears as a note and the system prompt is unchanged; usage lands on the turn author, including a subagent's; a member over budget is refused and a running turn pauses; removal stops the member's running turn and cancels their queue; two steering messages from two people are both delivered with authors.

**Acceptance:** all pass; every existing e2e test passes unchanged.

### WP5: the client (hub and UI)

**Owns:** `runners/hub.rs`, `runners/connection.rs`, `runners/registry.rs`, `runners/mirror.rs`, `src-tauri/src/commands.rs` (additive), `src/lib/api.ts` (additive), `src/store/agents.ts` (additive: project events, `by`), `src/features/multiplayer/`, small edits to `src/features/chat/` transcript rows and `src/features/workspace/` panel registration (`panels.ts`, `panels/registry.ts`, `panel-icons.ts`, `STANDALONE_KINDS`), and `e2e/hostile_host.rs`.

**Builds:**
- R3: a shared host is a runner of kind `shared`, connected with WP2's `Chamber` transport; its projects come from the host (no local project needed); the member directory and `you` per link; project events into the snapshot and the reducer; the pinned host key and accepted name stored in `runners.list` (the device key in `config.json`).
- Tauri commands and `api.ts` wrappers: `parse_invite`, `join_project`, `leave_project`, `share_project`, `create_invite`, `list_members`, `admit`, `deny`, `set_role`, `remove_member`, `revoke_invite`.
- UI from `ux.md` §2–5, §7, §9–11, §13: the computer indicator everywhere, share and join dialogs, the waiting room, letting people in, authorship in transcript rows and pending messages, the members panel, leaving and removing, offline state. Pure logic in `.ts` files with vitest tests next to them; components stay thin; `.tsx` files export components only.

**Depends on:** R0's types; WP2's `Chamber` transport (uses a fake transport until it lands); WP3 for the e2e path.

**Tests:** vitest for the pure modules (who's shown as author, "You" vs name, the computer label for each state, invite parsing for display, role lines, which controls a role sees); `e2e/hostile_host.rs`: a host that sends ids with `../` or absolute paths, oversize frames, refs outside `refs/muon/shared/<host>/`, a changed host key, or a rename, and the client ignores, refuses or asks as the protocol says.

**Acceptance:** tests pass; the running app is checked by hand with two app instances (separate `HOME`s) and a `muon-runner`: share, join with the code, see each other's messages attributed, approvals only enabled for approvers, remove, offline. If it can't be checked in the running app, the report says so.

**If a sixth agent is available,** split WP5: WP5a (Rust: hub, connection, registry, mirror, commands, hostile host tests) and WP5b (TypeScript: `api.ts`, reducer, `src/features/multiplayer/`, transcript rows).

### File ownership at a glance

| File | Owner in M1 |
|---|---|
| `protocol.rs`, `preferences.rs`, `chamber/mod.rs` | R0, then additive edits by anyone |
| `Cargo.toml` (muon-core) | WP2 |
| `chamber/keys.rs`, `invites.rs`, `members.rs`, `audit.rs`, `muon-runner/src/main.rs` | WP1 |
| `chamber/noise.rs`, `frame.rs`, `session.rs`, `wire.rs`, `server.rs`, `client.rs`, `limits.rs`, `runners/http.rs` (URL check only) | WP2 |
| `runners/auth.rs`, `dispatch.rs`, `wire.rs`, `journal.rs`, `host.rs`, `chamber/host.rs`, `chamber/redact.rs`, `engine/hosting.rs` | WP3 |
| `engine/multiplayer/*`, `engine/runner.rs`, `engine/emitter.rs`, `permissions.rs` | WP4 |
| `runners/hub.rs`, `connection.rs`, `registry.rs`, `mirror.rs`, `src-tauri/src/commands.rs`, `src/lib/api.ts`, `src/store/agents.ts`, `src/features/multiplayer/*` | WP5 |

## 4. Milestones

### M1: a self-hosted host, invites and authorship

Scope: R0 and WP1–WP5. Hosts are `muon-runner` or a desktop, reached over Tailscale, an SSH tunnel or a TLS proxy (no relay yet). No presence, no comments, no file editing by people.

Security can't wait for M2, so M1 already enforces roles, the permission floor and redaction on the host, and approval buttons are enabled only for approvers. What M2 adds is the full approvals experience.

Exit criteria:
- Two people on two machines share a project on a third (or one's Mac), with invites, the waiting room and the verification code.
- Every message, answer and change shows who did it, in the app and in what the model sees.
- Every test in §3 passes, including every security test in protocol §10.8 that M1 covers.
- Behind `multiplayer.enabled`, default off.

### M2: presence, approvals, and reaching home machines

- **Presence** (protocol §7, ux §6), in `chamber/presence.rs` (host fan-out, expiry) and `src/features/multiplayer/presence*`.
- **Approvals experience** (ux §8): whose turn, Needs you routing, notifications, `selfApprove` and the second-approver rule, the shared-input notice.
- **Mentions and addressed questions** in the composer and notifications; **comments** (`comments` capability).
- **Budgets UI** and usage in the members panel; **Activity** (audit log view).
- **`muon-relay`** (protocol §3.7, §12.9), a new crate, plus relay support in WP2's client and the host; `multiplayer.relays`.
- **Git fetch for members** (`git` capability) into `refs/muon/shared/<host>/…`.
- Extension API: read-only `members` and presence for extension panels.
- Turn `multiplayer.enabled` on by default once M2's exit tests pass and the app has been used for a week by two people.

These split cleanly across four agents: presence (host and UI), approvals and mentions (engine and UI), relay (new crate and client), comments and budgets (engine, host, UI).

### M3: live editing, if needed

- An editor for people in the code view, with leases, checked saves, follow mode and the three-way compare (protocol §6.2, ux §12), and agents working around leased files.
- Then decide on `edit.yjs` (protocol §6.3) with real use: build it only if people regularly want to type in the same file at once, or co-write long documents while an agent edits them. The deciding numbers to watch: how often a lease is refused because someone else holds it, and how often a save hits `stale`.

### M4: hosted servers

- The control plane and sandbox split, with an exec protocol between them (protocol §11.1).
- A gateway, tenancy, resource limits and abuse handling (§11.2–11.4).
- Accounts mapped to members; billing.
- Lent keys (`keys.lend`, protocol §9.3) as Chamber 0.2.

## 5. What happens to HTTP v1

Runner HTTP v1 (`remote-runners.md` §5) stays working through M1 and M2, beside `/chamber` on the same port. Once Chamber has carried single-user runners for one release without regressions, the desktop connects to runners over Chamber only, `pair` issues an owner invite, and `/v1/*` is removed a release later. `remote-runners.md` gets a pointer to this folder when M1 lands.

## 6. Open questions for the user

These need an answer before the parts they affect start:

1. **The name.** Is "Chamber" fine for the open protocol?
2. **A public relay.** Should Muon run one (e.g. for people sharing from a home Mac without Tailscale), with the cost, operations and abuse handling that brings, or ship only the self-hostable `muon-relay`? Affects M2.
3. **Default role for invites.** Viewer (least access, as now) or Collaborator (what most invites are for)?
4. **The waiting room.** Mandatory for every invite, or allow "let them in without asking" for viewer and commenter links (a public demo)?
5. **Sharing from the desktop in M1,** or require `muon-runner` first? Desktop hosting is the "Tobi's Mac" case and is more work (R4), and a Mac that sleeps is a poor host.
6. **Whose key pays.** Host pays with per-member budgets in 0.1 and lent keys in 0.2: agreed? And the default daily budget per person ($5)?
7. **Self-approval.** May an approver answer prompts from their own turns by default?
8. **Copies on members' devices.** Allowed by default (offline reading), or memory-only unless the project allows it?
9. **License for the spec.** The repository has no license yet; an open protocol needs one (for example CC BY 4.0 for the documents, and Apache-2.0 or MIT for reference code).
10. **Private threads.** Should members ever have threads others in the project can't see? (The owner can always see everything on their machine; 0.1 says so and has none.)
11. **Accounts.** Stay keypair-only, or plan sign-in (GitHub, OIDC) for hosted servers in M4?
12. **The terminal.** Is "owner only" right for the embedded terminal in shared projects, with admins allowed only on sandboxed hosts?
