# What's shared in a shared project

An audit of every piece of project and thread state: does it reach the members of a shared project today, and should it? Checked against the code on 2026-12-06. The rules themselves are in [`protocol.md`](protocol.md) §4.2 and §5.1; this is what's built.

## How state reaches members

A member's Muon gets a shared project's state in four ways. Anything that takes none of them stays on the host.

1. **The host's event log.** Every thread event (`AgentEvent`) goes into the host's journal (`runners/journal.rs`). A member's session replays it from their cursor, filtered to the projects they're in (`chamber/host/visibility.rs`), and their hub folds it like a local thread (`runners/sharing.rs`, `store/agents.ts`).
2. **Project items.** `ProjectEvent`s (shared, members, roles, invites, policy, avatars, folders) go into the same journal, in the same order. The member's hub folds them into `HostDirectory` (`runners/shared.rs`) and keeps them on disk, so they're there while the host is offline.
3. **Live engine news.** Most `EngineEvent`s describe the host's own settings and are dropped. Members get process output for threads they can see (but not of terminals other people opened), `contextChanged` and `memoryChanged`, `filesChanged` for threads they can see that someone is looking at (the host watches those threads' worktrees, from presence), and admins get waiting-room news.
4. **Commands the host answers.** Reads such as `readFile`, `changes`, `projectContext` and `listProcesses` go to the host, which checks the role and redacts. A Tauri command reaches the host only if it goes through the hub. Commands that take `State<Engine>` in `src-tauri/src/commands.rs` ask the member's own engine, which doesn't know joined projects.

What the member's UI keeps in local storage, or works out from events on its own, is per person.

## The audit

**Shared today:** yes, no or partly. **Should be:** yes; no, personal; or later.

| Item | Where it lives | Shared today | Should be | Notes |
|---|---|---|---|---|
| Thread list | Event log (`spawned`) | yes | yes | Every thread in the project, the owner's included (§4.4). Replayed when a member connects; their Muon keeps no copy of threads. |
| Titles and renames | Event log (`retitled`, the title in `spawned`) | yes | yes | Renaming someone else's thread needs approver (`rename`\*). |
| Status, steps, transcripts | Event log | yes | yes | Redacted on the way out: known secrets, and host paths shown relative to the project. |
| Done (archived) and reopening | Event log (`archived`) | yes | yes | Archiving someone else's thread needs approver. Auto-archive runs on the host, by the host's settings. "Not yet" on the Done toast is local (`done-store.ts`). |
| Deleting a thread | Event log (`deleted`) | yes | yes | Admins only. The member's hub drops the thread. |
| Folders | Host `~/.muon/projects/<id>/folders.json`; project items (`foldersChanged`) | yes (new) | yes | Until now members got `movedToFolder` with folder ids they couldn't resolve, a "Couldn't load folders" toast, and errors when they changed anything. Now the host records the whole list as a project item when the project is shared, and again after each change. Collaborators and up change folders through the host; viewers see them. |
| Which folder a thread is in | Event log (`movedToFolder`) | yes | yes | Already reached members; now the folders it names do too. Moving someone else's thread needs only collaborator: filing it doesn't change it. |
| Auto-grouping | Host engine; the host's `threads.autoGroup` and model keys | yes (results) | yes (results) | Runs only on the host, as each thread starts, members' threads included. Members' Muons don't run it for joined projects: the folders menu and ⌘K hide grouping there, and `auto_group_threads` refuses. Grouping on demand is the owner's. |
| Next steps | Event log (`nextStepsSuggested`); the host's `threads.suggestNextSteps` and model keys | yes (results) | yes (results) | Suggested on the host after each turn it ran, as titles are; a turn a member's Muon ran gets only the test command. Picking a step, which clears the row, is local (`muon.next-steps`). |
| Collapsed folders | UI local storage (`muon.folders`) | no | no, personal | |
| Thread sort order | UI local storage (`muon.threadSort`) | no | no, personal | The folders' order is part of the folders, so it's shared. |
| Thread pins | This Mac's engine (`pinned`) for its own threads; UI local storage (`muon.personalPins`) for a joined project's | no (fixed) | no, personal | Each Muon pins a joined project's threads for itself, layered over what the host sends (`store/personal-pins.ts`). They sit on top and open as pinned tabs like any pin (`thread-pins.ts`). `pinned` events never leave the host, and a member's hub drops any that arrive. The host's auto-archive goes by the owner's pins. |
| Pinned widgets and submissions | Event log (`widgetShown`, `widgetSubmitted`, `widgetCommandRan`, `widgetDismissed`) | yes | yes | The pinned dock's open state and closed versions are local (`muon.pinnedDock`). |
| Forks | Event log (`spawned` with `forkedFrom`); `fork` | yes | yes | Collaborator and up. |
| Checkpoints and turn diffs | Host refs `refs/muon/<thread>/<turn>`; `turnChanges`, `turnFileVersions` | yes | yes | Members read them through the host. |
| Thread branches | Host repository (`muon/<slug>-<id>`) | partly | later | Members see the branch's name. `fetchBranch` answers `unsupported`, so they can't fetch it, and "Create branch…" asks their own engine and fails. |
| Commit and merge | Host worktree; `commit`, `merge` | yes | yes | Approver and up. |
| Tasks and the task dock | Event log (`tasksChanged`); `editTasks` | yes | yes | Collaborators edit. Whether the dock is open is local (`muon.taskDock`). |
| Processes and their output | Host; `listProcesses`, `processOutput`, live `processOutput` | yes | yes | Viewers can read every process an agent or a widget started. Terminals people open aren't among them: see the next row. |
| Process ports | Event log (`processUpdated` carries `ports`) | partly | later | The links open `http://localhost:<port>` on the member's Mac, not the host's. The browser panel and widget previews do the same. |
| Terminals | Host; `openTerminal`, `writeProcessInput`, `shareTerminal` | no (fixed) | no, personal | A terminal is its opener's (`ProcessInfo.openedBy`): nobody else in the project hears that it exists, gets its output, or can list, read, stop, type into or share it (`not_found`). The owner's Muon runs them all and sees them all. Opening one is the owner's (`shell`), and an admin's where the project's policy says `shell: admin` and the host says it's sandboxed. "New terminal" shows only where you may open one. Shared with the agent, what the agent reads from it is a tool result in the thread, shown in full to everyone in the project: see "Fixed with this audit". |
| Artifacts | Host `threads/<id>/artifacts/`; `listArtifacts`, `readAsset` | yes | yes | Deleting one needs approver. |
| Attachments | Sent as blobs, kept with the thread on the host | yes | yes | |
| File previews (text, images, Markdown) | Host worktree; `readFile`, `readAsset` | yes | yes | Files that look secret are refused below admin, and everything is redacted. |
| HTML previews | Host worktree; the `muon-preview` scheme | yes (new) | yes | The scheme asked only this Mac's engine, so a joined thread's HTML showed "No agent …". It now goes through the hub, like `readFile`. |
| Changes panel | Host worktree; `changes`, `fileVersions`, `discardFileChanges` | yes | yes | Discarding needs approver. |
| Git panel (branches, history, compare, fetch) | Host repository; `git_*` Tauri commands, local engine only | no | later | A joined project's Git panel shows "No project …". |
| Host paths | The redactor rewrites them to `<project>/…` | no | no, by design | The host's paths stay on the host (§4.4). "Copy path" and "Reveal in Finder" are still offered in joined projects and have nothing to open. |
| Context document | Host `~/.muon/projects/<id>/context.json`; `projectContext`, live `contextChanged` | yes | yes | Admins edit it. Kept out of the log, since it's long and changes often. |
| Context build state | Event log (the context agent is a thread of kind `context`) | yes | yes | Members see a build as it runs. Only the owner starts one (it spends the host's keys). Builds also start automatically, by the host's settings. |
| Shared memory | `MEMORY.md` in the host's checkout; `projectMemory`, live `memoryChanged` | yes | yes | Admins edit it. |
| Private memory | `~/.muon/projects/<id>/memory.md` on each Mac | no | no, personal | A shared project's agents use none. |
| Schedules | Event log (schedule events); the host's scheduler | yes | yes | They fire on the host. Each has a payer (§9.9). |
| Reminders | Event log (`reminderSet`, `reminderFired`) | yes | yes | They fire on the host and show in the transcript. Only the person whose turn set one (`Reminder.setBy`) is notified (§9.9). "Seen" is local (`muon.reminders.seenAt`). |
| Permission rules ("Always allow") | Host `~/.muon/rules/<project>.json` | partly | yes (to read) | They apply to everyone's turns on the host. Only an admin's "Always allow" saves one; below admin it acts as "Allow once". No command lists the rules, so members can't see them. |
| MCP servers and hook approvals | Host `~/.muon` | no | later | Settings → MCP servers asks the member's own engine and shows an error for a joined project. The project overview hides the section. |
| Model for new threads | Host `~/.muon/projects.json` (`defaultModel`) | no | no, personal (`members` mode); later (`host` mode) | Members' new threads use their own default model. "Use X for new threads?" isn't offered in joined projects: it's the host's setting, and the host doesn't send it. |
| Smart models profile | Each Mac's `settings.json` (`agent.modelProfile`) | no | no, personal | Each loop owner's own in `members` mode, the host's in `host` mode. |
| Policy and budgets | Host `chamber/shared.json`; project items (`shared`, `policyChanged`) | yes | yes | Admins change them. |
| Members, roles, invites | Host `chamber/members.json`; project items | yes | yes | Invites go to admins only. |
| Extensions on or off per project | Host `~/.muon/projects/<id>/extensions.json` | no | no, personal | The host's extensions never render for members (§4.4); each person's own do. |
| Ticket board | The threads' task lists (shared), plus view settings in `muon.storage` (local) | no | later | The board is empty in a joined project: an extension's project scope comes from the member's own engine's list (`extension_projects`), which has no joined projects. |
| Other extensions' per-project state | Each Mac `~/.muon/extensions/.data/<id>/storage.json` | no | no, personal (later per extension) | Nothing in the extension API is per shared project yet. |
| External agents | Host `~/.muon/agents/*.json` and the project's extensions; event log (`participantJoined`, `externalMessage`) | partly | later | Members see who joined a thread and what was said. Mentions match the host's agents. The member's composer lists their own agents, and "Remove" asks their own engine and fails. |
| Dock layout, tabs, panel sizes | UI local storage (`muon.layout.<tab>`) | no | no, personal | A shared layout (`shareLayout`) is a thread event, and each person applies it with their own click. |
| Drafts | UI memory | no | no, personal | |
| Presence | Host memory, live only | yes | yes | Not in the log. |
| Comments | Not built | no | yes | `addComment` answers `unsupported`. |
| Usage per thread (tokens) | Event log (`usage`) | yes | yes | Each person's Muon prices it with their own model list. |
| Usage and cost per person | Host memory (budget spend); `usage` | no | yes | `usage` answers `unsupported`. Spend is counted only for `host`-mode budgets, and it resets when the host restarts. |
| Notifications | Each Mac, worked out from events | yes, per person (fixed) | yes, per person | System notifications and toasts follow `multiplayer/for-you.ts`: permission prompts for those who may answer them, questions for their addressees, reminders for whoever set them, "done" for the thread's author and the people who wrote in it. |
| "Waiting on you" | Each Mac, worked out from `status: waiting` | yes, per person (fixed) | yes, per person | It lists, and the tab, sidebar and Dock badges count, only what you can answer. A thread waiting on someone else keeps its place in the tree. |
| Read and unread | Not built | no | no, personal | |
| Browser panel | Each Mac's webviews | no | no, personal | Presence reports the page someone is looking at. |
| Provider keys, device key | Each Mac's `config.json` and key files | no | no, personal | They never travel (§9.13). |
| Editing files by hand (leases) | Not built | no | later | `acquireLease` and `saveFile` answer `unsupported`. |

## Fixed with this audit

- **Folders.** Described above, and in protocol §4.2 and §12.5. The host's journal records a shared project's folder list as a `foldersChanged` project item: once when the project is shared, again whenever the engine announces a change (`EngineEvent::FoldersChanged`, whoever made it: the owner, a member's command or auto-grouping), and once at start for anything that changed while nothing served the project. Repeating the same list records nothing. A stream that's started again carries over only each project's latest list. On the member's side, the hub folds the list into `HostDirectory`, keeps it with the other project items, and tells the window the way the local engine does (`foldersChanged`). The `folders` Tauri command answers from there, and `createFolder`, `renameFolder`, `moveFolder` and `deleteFolder` go to the host like `projectContext`. All four, and `moveToFolder`, need collaborator.
- **HTML previews** go through the hub, so a joined thread's HTML files preview like its other files.
- **Terminals are their opener's.** `ProcessInfo.openedBy` records who opened one (absent: the host's own user), and the journal learns it from each `processUpdated`. The visibility filter (`chamber/host/visibility.rs`) keeps a terminal's `processUpdated`, `terminalShared` and live `processOutput` from everyone but its opener; the owner's sessions still get everything. `listProcesses` leaves other people's terminals out, and `processOutput`, `stopProcess`, `writeProcessInput`, `resizeProcess` and `shareTerminal` on one answer `not_found` (`runners/dispatch.rs`). On the member's side, the hub passes a host's process output only for threads it mirrors from that host.
  - **Who opens terminals.** The owner, and admins only where the project's policy says `shell: admin` and the host is sandboxed (`HostAbout.sandboxed`, which `muon-runner` sets). A desktop is never sandboxed, so in a project shared from a Mac only its owner opens terminals: a terminal there is the host's own account, with no agent and no permission check in between (§4.2). The rule is `Directory::shell_role`, checked by `authorize`. "New terminal" is hidden where it isn't allowed: the processes panel, the thread menu, ⌘K, the "+" menu and the empty dock, and ⌃\` says why.
  - **What the agent reads from a shared terminal is shown in full.** When the owner shares a terminal with the agent, members still don't get the terminal, but the agent's `process_output` and `terminal_input` calls are tool calls in the thread, and their results are shown to everyone like any other tool output (§4.4), redacted as usual. Summarizing them only for members would hide nothing: a member's turn in `members` mode reads the thread's history, results included, on their own Muon. The owner chose to share, and the switch says so in a shared project: "What it reads shows in the thread, for everyone in the project."
- **Pins are personal.** The visibility filter drops `pinned` for every session, the owner's other devices included, and a member's hub ignores any that arrive from an older host. A member's Pin keeps the pin on their own Mac (`store/personal-pins-store.ts`, `muon.personalPins`): the agents store lays it over every update, so the thread sits on top and opens as a pinned tab, and the tab menu, the thread menu and ⌘K pin and unpin it the same way. Pins are kept only for threads on someone else's computer; this Mac's own threads, shared or not, still pin through the engine. `pin` from a member still answers `unsupported`.
- **Notifications and "Waiting on you" go by role and addressee** (`src/features/multiplayer/for-you.ts`):
  - permission prompts go to those who may answer them: approvers and up, but not an approver for their own turn (theirs by message or by loop) unless the policy says `selfApprove`; the owner always. Schedule proposals go to approvers, MCP server proposals to admins;
  - questions go to the people in `QuestionRequest.to`, or, addressed to nobody, to the thread's author;
  - reminders go to the person whose turn set them, now recorded as `Reminder.setBy` (the turn's author, else whose Muon ran it); missed ones at launch too;
  - "done", "failed", "started" and the auto-archive toast go to the thread's author (or a scheduled thread's payer) and the people who wrote in it.

  The same rules decide system notifications, toasts, the "Waiting on you" list, the tab and activity-bar badges, and the Dock badge and menu: the window tells the Dock which waiting threads are yours (`set_waiting_on_you`), and until it does, the Dock counts them all. Outside shared projects everything is yours, as before.
- **The project's model for new threads** isn't offered in joined projects any more ("Use X for new threads?"). Routing it to the host for admins would need a command and a project item for `defaultModel`, which is the `host`-mode item below. The host doesn't send its model, so members' new-thread composers keep their own default.

## Not yet shared

Each needs more than a small change:

- **Git panel and thread branches.** Add runner commands for the panel's reads (branches, history, compare), under `view` and `allowGitFetch`, and route the `git_*` Tauri commands through the hub. Build `fetchBranch`. Hide the writes ("Create branch…", fetch) in joined projects until then.
- **Permission rules, MCP servers and hooks, read-only.** A `projectRules` view command and the same for MCP and hook approvals. Hide the local-only settings sections in joined projects meanwhile.
- **Ports.** Show a port as the host's (`host:port` on Tailscale or the local network), or forward it through the session. Until then, say that it's on the host.
- **The ticket board and other extensions.** Let the extension host count joined projects in an extension's scope, and answer `agents.list` and `agents.tasks` from the hub's threads instead of the local engine.
- **External agents in joined projects.** List the host's agents for mentions, route `removeParticipant` through the hub, and hide the member's own agents from a joined project's composer.
- **Usage per person.** Build `usage` from the usage recorded in the log (§9.11), and keep host-mode spend across restarts.
- **The project's model for new threads** in `host` mode: send it in the project's items, use it as a joined project's default, and let admins set it through the host.
- **Personal pins on other devices.** A joined project's pins live in one Mac's local storage: they don't follow you to your other Macs, and pop-out windows read them when they open.
- **Comments and file editing,** as planned in `plan.md`.

## Personal by design

The dock layout and tabs, drafts, collapsed folders and steps, sort order, pins, the terminals each person opens, notifications and what waits on them, theme, the browser panel, each person's provider keys and smart-models profile (in `members` mode), the device key, private memory, which extensions each person has on, and read markers. Layouts others share and widgets pinned in a thread are suggestions and transcript items: they reach everyone, and each person decides for themselves.
