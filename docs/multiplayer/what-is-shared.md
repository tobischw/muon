# What's shared in a shared project

An audit of every piece of project and thread state: does it reach the members of a shared project today, and should it? Checked against the code on 2026-12-06. The rules themselves are in [`protocol.md`](protocol.md) §4.2 and §5.1; this is what's built.

## How state reaches members

A member's Muon gets a shared project's state in four ways. Anything that takes none of them stays on the host.

1. **The host's event log.** Every thread event (`AgentEvent`) goes into the host's journal (`runners/journal.rs`). A member's session replays it from their cursor, filtered to the projects they're in (`chamber/host/visibility.rs`), and their hub folds it like a local thread (`runners/sharing.rs`, `store/agents.ts`).
2. **Project items.** `ProjectEvent`s (shared, members, roles, invites, policy, avatars, folders) go into the same journal, in the same order. The member's hub folds them into `HostDirectory` (`runners/shared.rs`) and keeps them on disk, so they're there while the host is offline.
3. **Live engine news.** Most `EngineEvent`s describe the host's own settings and are dropped. Members get process output for threads they can see, `contextChanged` and `memoryChanged`, and admins get waiting-room news.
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
| Collapsed folders | UI local storage (`muon.folders`) | no | no, personal | |
| Thread sort order | UI local storage (`muon.threadSort`) | no | no, personal | The folders' order is part of the folders, so it's shared. |
| Thread pins | Event log (`pinned`) | partly | no, personal | The owner's pins reach everyone: pinned at the top, and opened as pinned tabs (`thread-pins.ts`). A member's Pin gets `unsupported` and a toast. See "Not yet shared". |
| Pinned widgets and submissions | Event log (`widgetShown`, `widgetSubmitted`, `widgetCommandRan`, `widgetDismissed`) | yes | yes | The pinned dock's open state and closed versions are local (`muon.pinnedDock`). |
| Forks | Event log (`spawned` with `forkedFrom`); `fork` | yes | yes | Collaborator and up. |
| Checkpoints and turn diffs | Host refs `refs/muon/<thread>/<turn>`; `turnChanges`, `turnFileVersions` | yes | yes | Members read them through the host. |
| Thread branches | Host repository (`muon/<slug>-<id>`) | partly | later | Members see the branch's name. `fetchBranch` answers `unsupported`, so they can't fetch it, and "Create branch…" asks their own engine and fails. |
| Commit and merge | Host worktree; `commit`, `merge` | yes | yes | Approver and up. |
| Tasks and the task dock | Event log (`tasksChanged`); `editTasks` | yes | yes | Collaborators edit. Whether the dock is open is local (`muon.taskDock`). |
| Processes and their output | Host; `listProcesses`, `processOutput`, live `processOutput` | yes | yes | Viewers can read every process in the project. That includes terminals the owner opened in a thread and didn't share with the agent; see "Not yet shared". |
| Process ports | Event log (`processUpdated` carries `ports`) | partly | later | The links open `http://localhost:<port>` on the member's Mac, not the host's. The browser panel and widget previews do the same. |
| Terminals | Host; `openTerminal`, `writeProcessInput`, `shareTerminal` | partly | yes, as is | Opening, typing and sharing a terminal with the agent are the owner's (`shell`). Members watch output and see `terminalShared`. |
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
| Reminders | Event log (`reminderFired`) | partly | yes | They fire on the host and show in the transcript. Every member's Muon pops a toast for each one, not only the person who set it (§9.9). "Seen" is local (`muon.reminders.seenAt`). |
| Permission rules ("Always allow") | Host `~/.muon/rules/<project>.json` | partly | yes (to read) | They apply to everyone's turns on the host. Only an admin's "Always allow" saves one; below admin it acts as "Allow once". No command lists the rules, so members can't see them. |
| MCP servers and hook approvals | Host `~/.muon` | no | later | Settings → MCP servers asks the member's own engine and shows an error for a joined project. The project overview hides the section. |
| Model for new threads | Host `~/.muon/projects.json` (`defaultModel`) | no | no, personal (`members` mode); later (`host` mode) | Members' new threads use their own default model. "Use X for new threads?" is still offered in joined projects and fails. |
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
| Notifications | Each Mac, worked out from events | partly | yes, per person | Every member gets "needs you" for each permission prompt and question, and "done" for every thread, whatever their role and whoever the question is addressed to. |
| "Waiting on you" | Each Mac, worked out from `status: waiting` | partly | yes, per person | It lists every waiting thread for everyone. It should list only what that person can answer. |
| Read and unread | Not built | no | no, personal | |
| Browser panel | Each Mac's webviews | no | no, personal | Presence reports the page someone is looking at. |
| Provider keys, device key | Each Mac's `config.json` and key files | no | no, personal | They never travel (§9.13). |
| Editing files by hand (leases) | Not built | no | later | `acquireLease` and `saveFile` answer `unsupported`. |

## Fixed with this audit

- **Folders.** Described above, and in protocol §4.2 and §12.5. The host's journal records a shared project's folder list as a `foldersChanged` project item: once when the project is shared, again whenever the engine announces a change (`EngineEvent::FoldersChanged`, whoever made it: the owner, a member's command or auto-grouping), and once at start for anything that changed while nothing served the project. Repeating the same list records nothing. A stream that's started again carries over only each project's latest list. On the member's side, the hub folds the list into `HostDirectory`, keeps it with the other project items, and tells the window the way the local engine does (`foldersChanged`). The `folders` Tauri command answers from there, and `createFolder`, `renameFolder`, `moveFolder` and `deleteFolder` go to the host like `projectContext`. All four, and `moveToFolder`, need collaborator.
- **HTML previews** go through the hub, so a joined thread's HTML files preview like its other files.

## Not yet shared

Each needs more than a small change:

- **Per-person pins.** Pins are personal, but today the owner's pins show for everyone and members can't pin. Member pins would be kept by the member's hub, per host, and applied over what the host says. The host's `pinned` events would then stop pinning threads on members' screens, and auto-archive on the host would still go by the owner's pins.
- **The owner's terminals.** A terminal the owner opens in a shared project's thread streams to every member, viewers included. Either keep terminals not shared with the agent off members' streams (in `visibility.rs` and `listProcesses`), or say so when the owner opens one.
- **Notifications and "Waiting on you" by role and addressee.** Use the member's role (`approvalControls`) and `QuestionRequest.to` when deciding what to notify about. Tell people about "done" only for threads they started or wrote in, and about a reminder only if they set it.
- **Git panel and thread branches.** Add runner commands for the panel's reads (branches, history, compare), under `view` and `allowGitFetch`, and route the `git_*` Tauri commands through the hub. Build `fetchBranch`. Hide the writes ("Create branch…", fetch) in joined projects until then.
- **Permission rules, MCP servers and hooks, read-only.** A `projectRules` view command and the same for MCP and hook approvals. Hide the local-only settings sections in joined projects meanwhile.
- **Ports.** Show a port as the host's (`host:port` on Tailscale or the local network), or forward it through the session. Until then, say that it's on the host.
- **The ticket board and other extensions.** Let the extension host count joined projects in an extension's scope, and answer `agents.list` and `agents.tasks` from the hub's threads instead of the local engine.
- **External agents in joined projects.** List the host's agents for mentions, route `removeParticipant` through the hub, and hide the member's own agents from a joined project's composer.
- **Usage per person.** Build `usage` from the usage recorded in the log (§9.11), and keep host-mode spend across restarts.
- **The project's model for new threads** in `host` mode: send it in the project's items and use it as a joined project's default. Meanwhile, don't offer "Use for new threads" in joined projects.
- **Comments and file editing,** as planned in `plan.md`.

## Personal by design

The dock layout and tabs, drafts, collapsed folders and steps, sort order, pins, theme, the browser panel, each person's provider keys and smart-models profile (in `members` mode), the device key, private memory, which extensions each person has on, and read markers. Layouts others share and widgets pinned in a thread are suggestions and transcript items: they reach everyone, and each person decides for themselves.
