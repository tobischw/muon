# Muon extension system audit: what extensions can't do, and what could move out of core

Few core features should move out. Most of what is in core really is engine, and the extensions that already exist are in the right place. The bigger payoff from expanding the API goes to third-party and bundled extensions: thread events, menus, marks, project-scoped data, secrets and model calls. Three problems in today's API should be fixed before adding more (start of section 2).

All paths are under `/Users/tobischw/muon/`.

---

## 1. What extensions can do today

### Manifest contributions

There are 23 contribution points, defined in `crates/muon-extensions/src/manifest.rs:107` and mirrored in `docs/schemas/muon-extension.schema.json`.

| Point | What it does | Where it runs | Consent (`capabilities.rs`) |
|---|---|---|---|
| `skills` | SKILL.md folders at the lowest precedence; skill packs | engine, runners too | Agents; `skills:scripts#…` is Code |
| `instructions` | System-prompt blocks by role, gated by `when` on the extension's own setting; 32 KB in total (`effective.rs:29`) | engine | Agents |
| `writingStyles` | Choices for `<writing_style>` | engine | Agents |
| `providers`, `modelProfiles` | Provider JSON files; which model serves each tier (built-in ids are reserved) | engine | Data `provider:<id>#…`; Low |
| `mcpServers` | stdio or HTTP servers, `readOnlyTools`, `unlessProviderTool` | engine process | Code `mcp:<name>#…` |
| `providerTools` | `webSearch` and `webFetch` | engine | Data |
| `hooks` | Command hooks for 8 events, with `failClosed` | engine, runners too | Agents `commandHooks:<Event>#…` plus Code |
| `commands` | `shell`, `prompt`, `panel` or `code`; listed in ⌘K | engine or UI | Code `shell:<id>#…` |
| `settings` | Own keys, 6 types | engine registry | Low |
| `permissionPresets` | "Always allow" patterns the user applies | engine | Low |
| `externalAgents` | A2A agents you can @-mention | engine | Data `externalAgent:<id>#…` |
| `sharingPresets`, `teams`, `runnerProfiles` | Defaults for sharing, teams and runners | engine | Low; teams are Muon |
| `layoutProfiles` | Dock layouts Muon suggests | UI | Low |
| `themes`, `editorThemes` | Color tokens; Monaco or VS Code editor themes | UI | Low |
| `previews` (mapping form) | A file extension mapped to a built-in renderer | UI | Low |
| `composerActions` | Composer buttons, 2 per extension | UI, drawn by Muon | none |
| `taskListActions` | A button next to a task list; runs a panel or code command | UI, drawn by Muon | none |
| `statusItems` | Title-bar text: 1 per extension, 24 characters, needs a `startup` `main` page | UI, drawn by Muon | none |
| `panels` | Sandboxed frames scoped `global`, `project` or `thread`; can go in the sidebar | iframe | Low |
| `previews` (code form) | A file preview drawn in a frame, as the default or under "Open with" | iframe | Low |

Top-level fields that matter: `main` (a hidden background page), `activation` (`lazy` or `startup`), `styles`, `permissions` and `supersedes` (bundled extensions only).

### Calls a frame can make

Defined in `src/lib/extension-host-api.ts`. The bridge checks each call (`src/features/extensions/host/permissions.ts`) and the engine checks again (`crates/muon-core/src/engine/extension_host.rs:152`).

| Area | Methods | Permission |
|---|---|---|
| Agents | `list`, `get`, `subscribe`, `tasks`; `ui.openAgent` | `agents:read` |
| | `transcript` (user and assistant text, tool titles only) | `transcripts:read` |
| | `send`, `startThread` (project, prompt, model) | `agents:write` |
| | `stop`, `resume`, `fork`, `answerQuestion`, `resolvePermission`, `configure`, `editTasks` | `agents:control` |
| Files | `list`, `read` (a thread's worktree and `artifact:` paths); `write` | `files:read`, `files:write` |
| Shell | `shell.run` (a thread's worktree, with the bash tool's timeout and caps) | `shell` |
| UI | `toast`, `openPanel` (own panels), `openFile`, `openUrl`, `setTitle`, `setStatus` | none |
| Commands | `execute` (its own, plus `muon.newThread`, `muon.openSettings`, `muon.createBranch`, `muon.showPanel:<kind>`); `register`/`unregister` (`main` only) | none |
| Settings | `get`/`set` its own keys; any key with `settings:write`, except `auth.command(s)` (`extension_host.rs:121`) | none, or `settings:write` |
| Storage | `get`, `set`, `delete`, `keys`: one global 1 MB JSON file per extension | none |
| Network | `net.fetch`: checked for every redirect; credential headers dropped across origins; 30 s; 1 MB text responses | `network:<origin>` or `network:*` |
| Clipboard | `writeText` | `clipboard:write` |
| Hooks | `hooks.on`/`off` (`main` only) | `hooks:<Event>` or `hooks:*` |

- **Muon calls the frame with** `init`, `command` and `hook`.
- **Events a frame receives:**
  - `context`, `theme` and `settingChanged`.
  - `agentEvent`: only `spawned`, `status`, `finished` and `tasks`, plus `text` and `tool` with `transcripts:read` (`host/agent-summary.ts` `toEventLite`).

### Consent model
- **Declared permissions** are `CODE_PERMISSIONS` (`crates/muon-extensions/src/lib.rs:47`) plus the `network:`, `hooks:` and `env:` prefixes.
- **Implied capabilities** come from contributions. Their ids end in a hash of their details, so a changed command, URL or matcher asks again (§23).
- **Groups:** Agents, Code, Data, Muon and Low. The high-risk groups show a "trust the publisher" notice.
- **Consent comes from the downloaded package.** An install fails if its capabilities differ from what the dialog showed. Updates that add capabilities ask again.
- **On load,** every non-bundled extension is checked against its grants. One that can do more than it was granted stays off.
- **Bundled extensions are trusted** with what they declare.
- **Enablement:** global, per project, and safe mode (bundled only).

### Limits and isolation
- **Frames:**
  - `sandbox="allow-scripts"`, with an opaque origin and no Tauri IPC key.
  - The CSP has `connect-src 'none'`, and `img-src` allows only the extension's own origin and `data:`/`blob:` (`src-tauri/src/extension_scheme.rs:35`).
  - A frame that navigates away is stopped.
  - 50 calls/s, 1 MB per message, 10 s to answer `init`.
- **Background pages** run once, in the main window, only while the app is open (`host/ExtensionHost.tsx`).
- **Code hooks** go through the webview: 60 s by default, 600 s at most, and only for local threads.
- **Command hooks:**
  - Run with `/bin/sh` in the worktree, in their own process group.
  - Get an absolute-only PATH, with Node and uv as managed runtimes (§21–22).
  - Values reach them as `MUON_SETTING_*` variables, never substituted into the command line.
- **MCP:**
  - Started lazily per project and server; stopped after 10 idle minutes.
  - A thread's tools are fixed when it starts.
  - No resources, prompts, sampling or elicitation.
- **Runners:** declarative contributions, command hooks and MCP run there. Frames, `main` pages and code hooks don't, and `muon-runner` has no webview (§18, "Extensions on runners").
- **Multiplayer:**
  - Frames see only their own engine's projects (`extension_projects`).
  - A host's extension UI never renders for members (`docs/multiplayer/protocol.md:481`).
- **Out on purpose:** code inside the engine, extensions calling each other, and slots that replace core UI (§6).

---

## 2. What extensions can't do today

### Fix these first

All three are fixed (2026-12-07; extensions-design.md §18, "Fixes before step 1").
- **`agents.answerQuestion` and `resolvePermission` can't be used.** They need a request id, but no event, summary or transcript item gives one to frames (`host/backend.ts:64`, `agent-summary.ts`). *Done:* `AgentSummary.waiting` and the lite `waiting` event carry `requestId`; what's asked only with `transcripts:read`.
- **`agents:control` can switch an agent to Full auto.** `agents.configure` accepts `mode: "fullAuto"` (`extension_host.rs:607`, `merge_options`). The consent sentence doesn't mention it (`capabilities.rs:335`), and §8 says code can't change permissions. Bundled Cost guard and Ticket board hold this permission. *Done:* refused for every extension, bundled ones too; the consent sentence names the modes it allows.
- **The `ui.openUrl` docs are out of date.** The comments say it uses the OS opener; it actually calls `openLink`, which follows `linksOpenIn` and usually opens Muon's browser panel (`features/browser/open.ts:14`). *Done.*

### Gaps

"Cheap" means safe and cheap to add. "Medium" and "Risky" name the risk.

| # | Gap | Today | Example that needs it | Verdict |
|---|---|---|---|---|
| G1 | Agent tools other than MCP; interactive tools like `ask_user` | MCP only. Engine tools are a hard-coded chain (`engine/turns/local.rs:388`, `turns/local/calls.rs:66`). MCP elicitation and sampling aren't implemented, though the pinned rmcp 3.11 has client handlers for them (`create_elicitation`, `create_message`). | A Linear tool that asks "Which ticket?" mid-call | Elicitation is **medium and safe** if it's never auto-answered. Tools backed by frames are **risky**: tool lists must stay fixed per thread for caching, and frames don't exist on runners. |
| G2 | Agent and project events beyond hooks | Frames get 6 lite event types. Missing: waiting (with request ids), checkpoint, `fileEdited`, `mergeChecked`, notices, usage per model, processes, and `filesChanged`, memory, context, skills and MCP changes | A Slack notifier for "needs approval"; a PR panel that refreshes on each checkpoint | **Cheap.** It's mapping in the bridge. Put tool inputs and file paths behind `transcripts:read`. |
| G3 | Transcript rows, inline widgets, fenced-block renderers | None. Mermaid is hard-coded (`chat/items/Markdown.tsx:53`). §21's fenced-block renderer was never built. | Draw ```` ```mermaid ```` blocks from an extension; a CI card in the thread | Muon-drawn widgets: **cheap**. A frame per block: **medium** (performance). Must never touch model history. |
| G4 | Status bar, thread-row marks, activity-bar badges | One text status item. Thread-row marks are hard-coded (`agents/AgentRow.tsx:80-111`). Badge counts are core only (`workspace/sidebar/views.ts`). | "Checks failing" mark on a thread's row | **Cheap**: declared icons, drawn by Muon |
| G5 | Context menus on threads, files, tabs and folders | All are pure `MenuGroup[]` builders (`agents/agent-menu.ts`, `inspector/file-menu.ts`, `workspace/panel-tab-menu.ts`, `top-tab-menu.ts`, `folder-menu.ts`) with no group for extensions | "Open PR" when right-clicking a thread | **Cheap** |
| G6 | Composer: `/`, `@`, attachments, buttons | Buttons exist. `/` lists skills only (`skills/slash.ts` `offeredSkills`). `@` comes only from `externalAgents`. No attachment providers. | `/standup` as a prompt command; "Attach Linear issue" | `/` for prompt commands: **cheap**. Attachment providers: **medium** (size, data path). |
| G7 | Settings pages with custom UI; secret fields | Plain controls only. Custom sections are core (`preferences/PreferencesPage.tsx:32`). | "Connect GitHub"; a budget table per project | **Cheap**: a frame page in Settings, same sandbox |
| G8 | Storage per project | One global file per extension (`extension_host.rs:235`; `docs/multiplayer/what-is-shared.md:63`) | Board columns per project | **Cheap** |
| G9 | Secrets | Only `user.mcp` gets `${secret:}` (`effective.rs:388`). Tokens end up in `storage.json` or `settings.json`, which CLAUDE.md forbids for secrets. | A GitHub or Linear token | **Medium.** Safe if each secret can be sent only to the origins it names. |
| G10 | Background work and schedules | A `main` page's timers, while the app is open, in the desktop only | Poll CI every 5 minutes; a nightly triage thread | Timers work today. Scheduled prompt commands in the engine: **medium**. |
| G11 | Network policy | Exact origins only; no subdomain wildcards; no remote images (CSP); text-only, 1 MB, no streaming | GitHub avatars; `*.atlassian.net`; a live CI log | `img-src` for granted origins and base64 bodies: **cheap**. Wildcards and streaming: **medium**. |
| G12 | Project files and git without the shell | `files.*` and `shell.run` need a thread. The engine's `git_*` methods (`engine/git_panel.rs`) aren't exposed. | A project-scoped TODO panel; a changelog panel from `git log` | Read-only: **cheap** (`git:read`). Git writes stay core. |
| G13 | Multiplayer | Joined projects are invisible to frames. No members or presence API, though one is planned (`docs/multiplayer/plan.md:470`). | The board in a joined project; who's here | Read-only people API: **cheap**. Acting in joined projects: **risky** (roles, host trust). |
| G14 | Notifications | `ui.toast` with no actions; no system notifications | "Thread X needs approval" while Muon is in the background | **Cheap**, rate-limited and following `notifications.native` |
| G15 | Prompt pieces and notes for a turn | Static `instructions`; hook `additionalContext`. No call to leave a note, though `Notes::leave` exists (`engine/notes.rs`). | "LIN-42 changed; read it again" | `agents.note`: **cheap**, append-only. Changing system-prompt pieces mid-thread: **risky** (prompt caching). |
| G16 | Routing and model selection hooks | Declarative `modelProfiles` only | "Use the fast model for tests" | A per-request hook is **risky** (cost, cache). Keep profiles declarative. |
| G17 | Permission-rule providers | Presets the user applies; `PreToolUse` and `PermissionRequest` hooks already allow and deny. Core reads a Guardrails setting directly (`engine/external/files.rs:24`). | A company extension that marks `secrets/**` protected | `protectedPaths` only narrows: **cheap**. Auto-allow rules from extensions: **risky**. |
| G18 | Diff and preview viewers | File previews only | Image diffs, notebook diffs | **Medium**, same sandbox |
| G19 | Browser panel | Can open a URL only. Pages are native webviews (`src-tauri/src/browser/mod.rs`). Comment mode isn't in the repo (a search finds nothing). | "Screenshot this page and attach it" | **Risky** (untrusted pages, sign-ins). Keep in core. |
| G20 | Per-thread data for panels | Lite transcript, tasks, files, total cost. No tool inputs or outputs, diffs, checkpoints, processes or ports. | A test-results panel | Tool I/O under `transcripts:read`, with caps: **cheap** |
| G21 | Organizing threads | Rename, Done, folders and pin are all missing; `resume` only reopens (`extension_host.rs:586`). `startThread` can't set a base branch, folder or mode. | Auto-tidy; a review thread from a branch | **Cheap**: all reversible, and delete stays out |
| G22 | Dialogs and pickers | None. A ⌘K code command can't ask anything without opening a panel. | "Which environment?" before a deploy | **Cheap**, drawn by Muon |
| G23 | Model calls for extensions | Must bring their own key through `net.fetch` | Auto-grouping; "summarize thread" | **Risky** (cost) unless capped and attributed |
| G24 | `when` clauses; keybindings | Only runtime commands have `when` | Hide "Open PR" without a branch | `when`: **cheap**. Keybindings: **medium** (conflicts). |
| G25 | Long-running processes | `shell.run` waits for the command; no streaming, no ports | Start a docs server from a panel | **Medium**: cleanup, personal terminals in shared projects |
| G26 | Code tier off the desktop | None on runners or shared hosts | A code hook guarding runner threads | **Risky.** An engine JS runtime was rejected (§22). Prefer declarative contributions and MCP. |
| G27 | Extensions calling each other | None, by design | — | Keep it that way |

---

## 3. What could move out of core

| Candidate | What it is | Extension today, or what it needs | Effort | Risk | Recommendation |
|---|---|---|---|---|---|
| Web UI prompt text | `prompt.rs:63,75` names the `web-ui` skill | Today: move it into `muon.building` `instructions` | S | Low (new threads only) | **Done** (2026-12-07): `muon.building` 1.1, `instructions/web-ui.md` |
| Guardrails coupling | Core reads `guardrails.extraProtectedPaths` (`engine/external/files.rs:24`) | G17 `protectedPaths` | S | Low | **Move** in Step 2 |
| `muon.git` commands | Planned in §21 (pull, prune merged `muon/` branches); never built | Today: shell commands | S | Low | **Build it, or drop it from §21** |
| Mermaid | `src/features/mermaid` (about 750 lines), `Markdown.tsx:53` | File previews work today; chat blocks need G3 | M | Medium: frames in long transcripts, theme parity | **Move later** (Step 4) |
| Auto-grouping | `engine/auto_group.rs` (645 lines), "Group threads" menu item | G21 folders, G23 model calls, G2 first message, G5 menus | M | Medium: cost; grouping only while the desktop is open; folders in shared projects | **Move later** (Step 3) |
| Thread titles | `engine/titles.rs` | Same APIs as auto-grouping | M | High | **Keep.** Titles are how you follow agents, and they must work on runners and shared hosts, in safe mode, and without the desktop. |
| Merge reminders | `merging/MergeReminders.tsx` and `reminders.ts` (about 100 lines) | G2 merge state, G14 toast actions, a core `muon.mergeThread` command | S | Low | **Kept in core** (2026-12-07): the same behavior also needs two core settings, joined projects and per-thread state that frames don't get (extensions-design.md §18, "Extension API step 1 as built") |
| Merging itself | `engine/merging.rs`, MergeBar, conflicts | Writes into the user's checkout | — | — | **Keep** (git) |
| Done and cleanup | Archive and the auto-archive sweep (`engine/archive.rs`); the cleanup banner (`agents/CleanupBanner.tsx`) | The banner's review list lives in the Threads sidebar, which would need a new slot | S–M | Medium (worse UX) | **Keep** |
| Git panel | `features/git` (about 1,060 lines), `engine/git_panel.rs` | G12 `git:read`, `ui.openDiff`, matching the SDK's React components, routing for joined projects (`what-is-shared.md:95`) | L | Medium–high | **Keep for now.** Revisit after Step 2. |
| Browser panel and comment mode | Native child webviews in the Tauri shell | Can't be an iframe. Comment mode isn't in the repo. | — | — | **Keep.** Expose comments to extensions later. |
| Terminals and processes | PTYs, process groups, sharing terminals with agents | — | — | — | **Keep.** Expose read-only events (G25). |
| Project memory | `engine/memory` (604 lines): tools, prompt, notes, shared in multiplayer | Would need tools the engine runs and system-prompt pieces that change | L | High (cache, multiplayer) | **Keep** |
| Presence and multiplayer UI | The Chamber protocol, identity, roles | — | — | — | **Keep.** Add a read-only people API (G13). |
| Skills | Loader, `skill` tool, `/name`, panel | Skill content already ships in extensions | — | — | **Keep the runtime** |
| `auth.command` | Key commands (`key_commands.rs`) | Refused to extensions on purpose (`extension_host.rs:121`) | — | — | **Keep** |
| File watcher | `engine/file_watch` (in progress) | Infrastructure | — | — | **Keep.** Forward `filesChanged` (G2). |
| Layouts | Profiles already in `muon.layouts`; `suggest_layout` and applying them are dock code | — | — | — | **Done.** Keep the rest. |
| Schedules and reminders | `engine/schedule` (2,271 lines): pending threads, triggers | Thread lifecycle | — | — | **Keep both** (reminders share the trigger engine) |
| Ticket board | Already `muon.ticket-board` | Gains from G2, G8 and G13 | — | — | **Improve it** |
| Model profiles | Already in `muon.providers`; routing is core | — | — | — | **Done** |
| Pop-out windows | `src-tauri/src/popout.rs` | Native windows | — | — | **Keep** |
| Screenshot tool | `muon-harness/src/tools/screenshot.rs` | Could be a bundled MCP server | M | The tool's name and `visual` prompt text change; Chromium setup | **Keep for now** |
| PR helper | Already an extension, using `gh` through the shell | G9 secrets, G4 marks, G5 menus | — | — | **Improve it** |

---

## 4. Proposed API expansion, in order

**Before Step 1:**
- Fix the three problems listed at the start of section 2.
- Move the web UI prompt text into `muon.building`.
- Build or drop `muon.git`.

### Step 1: Thread events, organizing threads, and more UI drawn by Muon (M)

**Built (2026-12-07)**, as extensions-design.md §18 "Extension API step 1 as built" records. Differences from the plan below: the `tasks` event also carries the list (so Ticket board needn't read it again); `when` clauses apply to composer buttons and `/` too; `ui.notify` sends only while Muon isn't focused and resolves to whether it did; merge reminders stayed in core (the §3 row says why). The cross-check this asks for (§5, question 9) is in place: `validate.rs` compares the schema's contribution points with the manifest types, `contributes.test.ts` checks the filter's kinds against the schema, and `docs/schemas/when-clauses.json` is run by the Rust validator, the UI and the packer.

**API**
- **New lite events:**
  - `waiting {agentId, requestId, kind, title}`, with tool input only under `transcripts:read`;
  - `checkpoint`, `fileEdited` (paths under `transcripts:read`) and `merge {state}`;
  - project events `filesChanged`, `memoryChanged`, `contextChanged` and `skillsChanged`, carrying only the project id.
- **New `ExtensionAgentCall` variants:** `rename`, `archive {archived}`, `moveToFolder`, `pin`. `startThread` gains `base?`, `folder?`, and `mode?` limited to Ask or Auto-edit.
- **New core command:** `muon.mergeThread`, which opens Muon's merge confirmation, as `muon.createBranch` does.
- **Manifest:**
  - `menus: { thread|file|tab|folder: [{command, when?}] }`;
  - `commands[].when` and `commands[].slash`;
  - `threadMarks: [{id, icon, tooltip}]`.
- **Host calls:** `ui.setThreadMark(agentId, markId, on)`, `ui.setBadge(panelId, n)`, `ui.toast({actions})`, `ui.notify`, and `ui.pick`, `ui.confirm` and `ui.input`.

**Security and consent**
- Muon draws everything, and menus run commands only when the user clicks.
- Notifications are rate-limited and say which extension sent them. No API deletes threads.
- New permission `threads:organize` (Muon group): "Renames your threads, files them in folders and moves them to Done."
- `notifications` (Low): "Sends you system notifications."
- Menus and marks (Low): "Adds items to thread and file menus", "Shows marks on your threads."
- Either drop `mode` from `configure`, or add `agents:mode`: "Can switch agents to Full auto, where they never ask."

**What moves:** merge reminders (the pilot). PR helper gets a status mark, and Ticket board stops refetching on every event.

**Tests**
- A row in `bridge.test.ts` for each new method.
- `agent-summary.test.ts` for the new events.
- `extension_host.rs`: the `evil.probe` extension is refused rename and archive without the grant, and refused Full auto.
- `engine/e2e/extensions.rs` drives archive and rename through a dev extension.
- `sdk.test.ts` and `sdk-dts.check.ts` catch drift between the SDK and the contract.
- New probe rows in `tools/security/hostile-extension`.
- Rules added to `validate.rs`, the schema JSON and `tools/mock-marketplace/lib/manifest.mjs`.
- A `muon-samples.thread-tidy` demo, checked by `pnpm test:marketplace`.

### Step 2: Project scope, secrets and read-only git (M)

**API**
- `storage.*({projectId?})`, kept in `.data/<id>/projects/<pid>.json`.
- `contributes.secrets: [{key, title, origins[]}]`, drawn in Settings as password fields and saved in `config.json` (mode 0600).
- Host calls `secrets.has`, `set` and `delete`, with **no `get`**.
- `${secret:key}` in `net.fetch` headers and body, and in the extension's MCP env and headers, filled in by the engine only for that secret's declared origins, and checked again on every redirect.
- `projects.list`.
- `files.list/read({projectId})` on the project's checkout.
- `git.branches/log/compare/commitFiles/status`, reusing `engine/git_panel.rs`.
- `ui.openDiff`.
- `img-src` in the CSP extended to the extension's granted origins.
- `contributes.protectedPaths`.

**Security and consent**
- The frame never holds a secret value, so it can't send one elsewhere. A frame can still leak whatever it reads by navigating away, which is already documented.
- "Keeps your Linear key and sends it only to api.linear.app" (Data).
- `git:read`: "Reads your projects' branches, history and changes" (Data).
- `protectedPaths`: "Keeps agents from reading `secrets/**` without asking."

**What moves:** the Guardrails coupling. The Git panel becomes a candidate. PR helper can use the GitHub API, and Ticket board can keep state per project.

**Tests**
- Engine tests for secrets:
  - no secret goes to the wrong origin, or after a redirect to another origin;
  - no secret appears in replies, problems or logs.
- The `config.json` lock (audit item 8).
- Storage isolation per project.
- An e2e for `git:read` on a temporary repository, after `e2e/git_panel.rs`.
- A CSP test in `extension_scheme.rs`.
- A probe that tries to read secrets.
- A Linear-style mock-marketplace demo against a local fake API.

### Step 3: Model calls for extensions (M)

**API**
- `ai.complete({tier: "fast"|"standard", system, prompt, maxTokens ≤ 2048, json?})`, through the `short_answer.rs` path that titles already use.
- A daily budget per extension, `extensions.modelBudgetUsd`.
- `EngineEvent::ExtensionUsage`, shown on the extension's page and in Cost guard.

**Security and consent**
- `models` (Data): "Sends text it chooses to your model provider, using your keys, up to $0.25 a day."
- No tools and no images. The text can only include what the extension can already read.

**What moves:** auto-grouping, as a bundled extension that also contributes the "Group threads" menu item. Titles stay in core.

**Tests**
- A scripted-model e2e that recognizes the system prompt, as the title tests do.
- Refusal over budget, and attribution.
- vitest for the grouping logic.

### Step 4: Inline content drawn safely (M–L)

**API**
- `contributes.renderers: [{fence[], entry, maxHeight?}]`: a frame per block, mounted only when visible, a cap on live frames, and plain code as the fallback.
- `previews` with `diff: true`, which get `{before, after}`.
- `agents.showCard(agentId, WidgetNode)`, using the existing vocabulary in `engine/widgets/schema.rs`. It's display only and never enters model history.
- `contributes.settingsPages`.

**Security and consent**
- Same sandbox. A renderer gets only its block's text.
- Cards are labeled with the extension's name, so they can't pass as the agent's, and need `agents:write`.
- Renderers (Low): "Draws mermaid blocks in conversations."

**What moves:** Mermaid becomes `muon.mermaid`.

**Tests**
- vitest for choosing a renderer and for the frame cap.
- A hostile block frame in the probe.
- A check in the running app.
- Extend `muon-samples.extra-previews`.

### Step 5: Agent features through MCP, and notes (M)

**API**
- MCP elicitation shows Muon's question card. The thread counts as waiting, and no permission mode answers it.
- MCP prompts appear under `/` and in ⌘K; MCP resources can be attached.
- MCP sampling goes through Step 3's budget.
- `agents.note(agentId, text)`, through `Notes::leave`, needs `agents:write`.
- No second tool mechanism: MCP covers tools, runs on runners, and keeps tool lists cacheable.

**Security and consent**
- Implied: "Can ask you questions while agents work."
- Notes are append-only, so prompt caching holds.

**What moves:** nothing from core. This step is for third-party extensions.

**Tests**
- Give the MCP fixture server (`muon-harness/src/mcp/fixture.rs`) elicitation, prompts and sampling.
- `engine/e2e/mcp.rs`: a tool that asks, answered through `answer_question`, in both Ask and Full auto.
- `engine/e2e/notes.rs`.

---

## 5. Risks and open questions for you

1. **`agents.configure` and Full auto:** should `mode` be removed for non-bundled extensions, or get its own high-risk permission? *Decided (2026-12-07): no extension may switch to Full auto, bundled ones included; Ask and Auto-edit stay.*
2. **How much should move?** I'd keep titles, the Git panel, the cleanup banner, memory, schedules, the browser and terminals in core. Do you read "extensions first" as covering existing core UI too?
3. **Desktop only:** frames, `main` pages and code hooks never reach runners or shared hosts. Is "the code tier is desktop only" acceptable, with everything agent-facing kept declarative or in MCP?
4. **Extension model spend:** what default daily budget? Do bundled extensions get an exemption?
5. **Secrets with no `get`:** this blocks OAuth refresh and request signing. Allow `get` behind a higher-risk consent line?
6. **New UI surfaces:** steps 1–4 add menus, marks, badges, renderers, cards and settings pages. Cap it there, given bb's 40 slots?
7. **Joined projects:** should extensions act in them as the member, with the host checking roles? A host's command hooks already judge members' tool calls.
8. **Performance:**
   - every text delta is forwarded to frames with `transcripts:read`;
   - code hooks go through the webview on every tool call;
   - many renderer frames in one transcript would add up.
9. **Rules copied in four places (audit item 6):** every new contribution point means edits to `validate.rs`, the schema JSON, `tools/mock-marketplace/lib/manifest.mjs`, `tools/marketplace/lib/store.mjs` and `src/features/extensions/contributes.ts`. Add a cross-check test first?
10. **Browser comment mode:** it isn't in the repo. Where is it being built?
11. **Coordination:** whoever owns the in-progress skills work, the file watcher work and `protocol.rs` needs to agree on Step 1's new events.

### Critical Files for Implementation
- /Users/tobischw/muon/src/lib/extension-host-api.ts
- /Users/tobischw/muon/crates/muon-core/src/engine/extension_host.rs
- /Users/tobischw/muon/crates/muon-extensions/src/manifest.rs (with `validate.rs` and `capabilities.rs` beside it)
- /Users/tobischw/muon/src/features/extensions/host/backend.ts (with `agent-summary.ts` and `frames.ts`)
- /Users/tobischw/muon/docs/schemas/muon-extension.schema.json
