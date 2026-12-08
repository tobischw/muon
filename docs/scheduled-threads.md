# Scheduled threads

A user can ask "after the UI refactor finishes, run a linter audit". Muon turns that into a **scheduled thread**: a real thread in the sidebar that hasn't started yet. It waits for its trigger, then runs its prompt like any other thread. Until then it makes no model calls. When nothing needs to run ("in 10 minutes, remind me to stretch"), the same scheduler holds a **reminder** instead (§8). Work that repeats ("every Monday morning, pull main and check the dependencies") is a **recurring schedule**, which starts a fresh thread each time (§9).

Code: `crates/muon-core/src/engine/schedule/` (engine), `src/features/schedule/` (UI).

## 1. The model

A scheduled thread carries a `Schedule` (in its thread record, and announced by the `scheduled` event):

- `prompt`: what it's asked to do once it starts.
- `trigger`: a list of conditions. **Every condition must hold.**
  - `afterThreads { threadIds, when: allDone | anyDone }`: other threads are done.
  - `at { time }`: a moment, picked in the user's local time (stored as ms since the epoch).
- `state`: `waiting`, `blocked` (needs the user) or `fired`.
- `base`: what its worktree is planned to start from (§4).
- `scheduledBy`: the thread whose agent proposed it, if it wasn't the user.

There are only two condition types, and they compose: "after the refactor, but not before 18:00" is both conditions. `afterMerge` was left out; it can be added as a third condition type without changing the rest.

### When a dependency counts as done

Watching a thread includes its subagents, so a dependency is **done** when:

- it was moved to Done, or
- it's idle after a finished turn: its last turn's end is recorded, nothing is queued, and none of its subagents is running.

Otherwise it's **running**. A dependency that is itself a pending scheduled thread counts as **scheduled**, which is still waiting, so schedules can chain.

| Dependency | `allDone` | `anyDone` |
|---|---|---|
| all done | fires | fires |
| some done | waits | fires |
| one failed or stopped (or interrupted when Muon closed) | **blocked** | waits, unless all failed or stopped, then blocked |
| deleted | dropped from the list, with a notice | same |
| every one deleted | blocked | blocked |

**Blocked** means the thread shows amber "Needs you" with the reason ("'UI refactor' failed") and **Run anyway** or **Cancel**. If the user fixes the dependency instead (retries it and it finishes), the schedule unblocks by itself and then fires.

An idle thread counts as done even if its last message asked the user something in plain text. Questions asked with `ask_user` keep it waiting, which counts as running.

### Time

`at` fires when the time comes. If the time passed more than an hour before Muon could notice (because Muon was closed or the computer was asleep), the schedule is blocked with "Its time, 18:00, passed while Muon was closed" rather than starting a task hours late. It stays blocked until the user runs it or edits it, even though the time has passed.

## 2. Scheduling from natural language

The thread agent has two tools, offered to threads only (not to subagents, scouts or context agents):

- `list_threads`: the project's threads, most recently active first. Each line has the id, title, status (running, done, failed, stopped, scheduled), last activity, branch and the first line of its last answer. The output starts with the current local time, so the agent can turn "at 6" into a time.
- `schedule_thread { prompt, title?, after_threads?, wait_for?: all|any, at?, in_minutes? }`: proposes a scheduled thread. `at` is `2026-12-05T18:00` (local) or RFC 3339 with an offset; `in_minutes` is for relative times ("in 10 minutes"), measured from now.
- `schedule_reminder { message, after_threads?, wait_for?, at?, in_minutes? }`: sets a reminder (§8).

The agent decides which threads the user means. THREAD_GUIDANCE tells it: when the user asks for something later, after other work or at a time, don't do it now; use `schedule_thread` for work and `schedule_reminder` for reminders and notifications, with `list_threads` to find threads and the time. It also tells it never to wait or schedule with `sleep`, background timers, `at`/`cron` or `osascript` notifications: they die with Muon, and the user can't see or cancel them. Subagents are never named directly. Their thread is watched instead.

`schedule_thread` doesn't create anything by itself. It emits `scheduleProposed` and waits, with the agent's status "waiting", for the user's answer to the **confirmation card** in the transcript:

> Scheduled: Linter audit · starts after 'UI refactor' (running), 'Theme fixes' (done)
> Builds on the 'UI refactor' branch
> Confirm · Edit · Cancel

The statuses on the card are live. **Edit** opens the schedule picker, prefilled. Confirming creates the thread and resolves the proposal (`scheduleProposalResolved { threadId }`), and the agent is told the thread's id. Cancelling tells the agent not to schedule it again unless asked. If the agent is stopped first, the proposal is withdrawn as cancelled.

From the **composer**, the user can schedule directly with ⌘⇧↵ or the clock button next to send. The picker offers a searchable list of the project's threads with live statuses (all/any once two are picked) and an optional date and time. No confirmation card is shown, because the user made the schedule themselves.

## 3. What users see

- **Sidebar:** a "Scheduled" group near the top. Each row has a clock instead of a status glyph and a line like "Waiting for 2 threads", "Waiting for UI refactor" or "At 18:00". Blocked rows show amber "Needs you". Hovering lists the dependencies with live statuses, and clicking one opens it.
- **Thread view before it fires:** the plan instead of a conversation. It shows the prompt, the dependencies (live, clickable), the time, what it builds on, and **Run now**, **Edit** and **Cancel**. Cancel deletes the thread, since it never ran.
- **When it fires:** the usual notification ("Linter audit started: UI refactor finished"). The transcript opens with a quiet "Started: UI refactor finished" line, then runs normally.

## 4. When it starts, and what it builds on

The scheduled thread gets its worktree and branch (`muon/<slug>-<id>`) when it's created, like any thread, but nothing happens in it until it fires. When it fires, Muon:

1. Marks it `fired` (`scheduleFired { reason }`).
2. **Chooses its base** and moves the untouched worktree there (`git reset --hard`, only if it has no changes or commits of its own):
   - **The branch of a finished dependency**, when exactly one finished dependency has commits that the project's checkout doesn't. This is the usual case: "lint the refactored code" should see the refactor, which hasn't been merged yet.
   - **Otherwise, the project's checkout (HEAD) as it is now.** That covers no unmerged work, dependencies already merged (their work is in HEAD), and several dependencies with unmerged branches. In the last case the thread is told which branches it doesn't have. Muon never merges branches on its own.

   The confirmation card and the plan show the planned base: the branch of the one dependency that has a branch, or the current checkout. Muon decides again at fire time with the rule above, because branches change while it waits.
3. Leaves the thread a note (persisted like other notes) after its prompt. The note says what it waited for, each dependency's state, branch, id and last report (trimmed to 1,500 characters), the time if it had one, and where its worktree starts.
4. Queues the prompt as its first message. From here it's an ordinary thread.

**Run now** fires the same way, whatever the dependencies are doing, and their partial reports are included.

## 5. Persistence and restarts

- The schedule lives in the thread record (`threads/<id>.json`, `schedule`), so pending threads come back on launch like any thread. It's also announced through events (`scheduled`, `scheduleChanged`, `scheduleBlocked`, `scheduleFired`), so the UI rebuilds it by replaying them.
- On launch the scheduler looks at every pending schedule right away. A trigger met while Muon was closed fires then, provided it's still relevant: deleted dependencies are dropped, failed or interrupted ones block, and times more than an hour old ask the user (§1).
- Shutting down stops the scheduler, so nothing fires while Muon is closing.
- Pending scheduled threads are never auto-archived. One the user moves to Done waits there and doesn't fire until it's reopened.

## 6. How the engine watches

The scheduler wraps the event sink. Any `status`, `archived`, `deleted`, `finished` or `checkpoint` event wakes it, and it also looks every 10 seconds and when the next `at` time comes. Each look evaluates every pending schedule from live state. The evaluation is a pure function (`schedule/trigger.rs`), so events are only a signal to look again, never a source of truth. That makes a missed or reordered event harmless. The periodic look also covers the moment between a dependency's `idle` and the recording of its turn's end (its last commit and checkpoint).

## 7. Wire

- Events: `scheduled`, `scheduleChanged`, `scheduleBlocked { reason }`, `scheduleFired { reason }`, `scheduleProposed { proposal }`, `scheduleProposalResolved { proposalId, threadId }`, `problemReported { report }`; for reminders, on the thread that set them: `reminderSet { reminder }`, `reminderFired { reminderId, message, reason }`, `reminderCancelled { reminderId }`.
- Commands: `schedule_thread { projectId, request }`, `update_schedule { threadId, edit }`, `cancel_schedule { threadId }`, `run_now { threadId }`, `resolve_schedule_proposal { proposalId, edit | null }`, `cancel_reminder { threadId, reminderId }`.

## 8. Reminders

"In 10 minutes, send me a notification to say hi" or "tell me when the refactor is done" needs no thread: nothing runs. The agent calls `schedule_reminder` instead, and the scheduler holds a **reminder**: a `message` and a `trigger` of the same conditions as a scheduled thread (`at`, `afterThreads`), judged by the same rules (§1).

- **Where it lives:** in the record of the thread whose agent set it (`threads/<id>.json`, `reminders`), announced with `reminderSet`. It comes back on launch with its thread, and one due while Muon was closed fires on the first look; one more than an hour late is blocked instead ("Its time, 18:10, passed while Muon was closed"). Deleting the thread deletes its reminders. Moving it to Done doesn't stop them.
- **No confirmation card.** The user asked for it in plain words and nothing runs, so it's set at once. The tool's result tells the agent when it fires.
- **Sidebar:** in the Scheduled group, after scheduled threads, with a bell, the message and "At 18:10" or "Waiting for UI refactor". Blocked ones show amber "Needs you" and the reason. Hovering shows Cancel; clicking opens the thread that set it.
- **When it fires:** the reminder is removed and `reminderFired` is emitted. The UI shows a notification with the message as its title and "Reminder" below (natively too, when Muon isn't focused), and the thread's transcript gets a quiet "Reminder: Hi" line. No model is called. A reminder that fired before the window connected (on launch) is announced when it does, once.

## 9. Recurring schedules

"Every Monday morning, pull this and spin up this thread" is a **recurring schedule**: a template, not a thread. Each time it comes round it starts a fresh thread with its prompt, so runs never share a conversation or a worktree.

Code: `schedule/recurring.rs` (store, firing), `schedule/recurrence.rs` and `schedule/cron.rs` (the time math, pure), `src/features/schedule/recurring*.ts` and `Recurring*.tsx` (UI).

### The model

`RecurringSchedule { id, projectId, title, prompt, recurrence, timeZone, base?, fetchFirst, options, folderId?, enabled, payer?, lastRun?, nextRun?, runner?, createdAt }`.

- `recurrence`, read in `timeZone`:
  - `daily { at }`
  - `weekly { days, at }`, with days 0 (Sunday) to 6 (Saturday)
  - `everyHours { hours, from }`: every N hours of real time from a first run
  - `monthly { day, at }`: on the last day in months shorter than `day`
  - `cron { expression }`: 5 fields (minute, hour, day of month, month, day of week) with `*`, ranges, steps, lists and names. When both day fields are set, either one matches, as in Vixie cron. The parser is our own (`cron.rs`, about 100 lines). A crate would bring its own time types, and DST is handled once, for every kind, by the code around it.

  Runs can't come closer together than every 15 minutes.
- `timeZone`: its author's IANA zone, so "9:00" stays 9:00 for them on a runner in UTC. Times come from the system's time zone database through `jiff`, which was already in the tree. A time that a DST change skips runs just after the gap (2:30 becomes 3:30). A time that happens twice runs once, the first time. `everyHours` counts real hours, so it keeps its rhythm across a change.
- `base`: what each run's worktree starts from, e.g. `origin/main`. Without one it's the project's main branch as it is at that moment (`origin/HEAD`'s branch, else `main` or `master`). With `fetchFirst` and no base, it's the remote's copy of that branch.
- `fetchFirst`: run `git fetch --all` in the project before the worktree is made. That updates only remote-tracking refs. The user's checkout, branches and files aren't touched.
- `options` (model, effort, mode) and `folderId` apply to every run.
- `enabled`, `nextRun` (absent while off) and `lastRun`: `started { due, threadId }`, `missed { due }` or `failed { due, error }`.
- `payer`: whoever created it, last changed it or turned it on (multiplayer, below).
- `runner`: set by the desktop's hub for a schedule that lives on a runner, like `AgentInfo.runner`.

It's project state, in `projects/<id>/schedules.json`, and the UI hears the whole list as `recurringSchedulesChanged { projectId, schedules }` (an engine event, like `foldersChanged`). Each run's thread records which schedule started it in its `Schedule.recurring { scheduleId, title }`, so its past runs are found from the threads themselves, and deleting a schedule leaves them be.

### A run

When `nextRun` comes, the scheduler (the same loop as §6, which also wakes at the next run) **claims** it first. It moves `nextRun` past now and saves it before anything starts, so a run never starts twice. Then it:

1. fetches, if asked;
2. resolves the base and makes a worktree on a new branch from it;
3. creates the thread, titled "Weekly dependency check · Mon Dec 7", in the schedule's folder. It carries a fired `Schedule` (with `recurring` and the payer), announced with `scheduled` then `scheduleFired { reason }`;
4. leaves it a note: which schedule, how it repeats, when this run was due, and where the worktree starts (`origin/main` at a commit, fetched just now);
5. queues the prompt as the payer's message, and records `lastRun`.

The thread opens with a quiet "From the weekly dependency check" line. If the fetch or the base fails, nothing starts and `lastRun` is `failed` with the error. A project whose folder is gone turns its schedules off.

### Missed runs

Schedules fire only while their engine runs: Muon for this Mac's projects, the runner for its own. Each look compares `nextRun` with now, so closing Muon, quitting it or putting the Mac to sleep all come down to the same case:

- **Within the grace window** (`threads.missedRunGraceHours`, 12 by default): it runs once, for the latest run that came round, with "Due Mon Dec 7, 9:00, while Muon was closed or asleep" as its reason.
- **Beyond it:** nothing starts. `lastRun` is `missed`, which shows as "Missed Mon 9:00", and it waits for the next one.

Several missed runs never start several threads. The next run is the first one after now.

### Run now, Skip next, off

- **Run now** starts a run at once. The next run stays when it was.
- **Skip next** moves `nextRun` on by one run.
- **Off** clears `nextRun`. On again counts from now, so runs that came round while it was off don't start.
- **Delete** removes the schedule. The threads it started stay.

### Where it runs

- **This Mac's projects:** the desktop's engine fires them while Muon is open.
- **A project on a runner, or a shared project:** the schedule lives on the host and fires there, so a runner fires it with no desktop open (`muon-runner up` runs the scheduler while serving). The host's journal records the list as a `recurringSchedulesChanged` project item for the projects it shares, so members who were away see it. Clients change it through the host with `createRecurring`, `updateRecurring`, `setRecurringEnabled`, `deleteRecurring`, `runRecurringNow` and `skipNextRecurring`. Creating one takes `send`. Changing someone else's takes `approve`, because it runs on their account.
- **HTTP v1 runners**, which take threads of this Mac's projects, don't hold recurring schedules. Those schedules stay on this Mac.

### Multiplayer

A recurring schedule has a **payer**, as a one-shot schedule does (multiplayer/protocol.md §9.9): whoever created it, last changed it or turned it on, or, for an agent's proposal, whoever confirmed it. Each run's first message is the payer's, and the run's thread carries a fired schedule. So its turn is offered to the payer's Muon, waits up to 12 hours if they're away (then `scheduleRunMissed`), and runs on the host's keys under `awayRuns: host`, as §9.9 describes.

**Keep-awake** (`multiplayer.keepAwake`) counts only running work. A schedule that's waiting keeps no laptop up. Its run keeps the Mac awake only while the run works, like any agent.

### From natural language

`schedule_thread` takes `repeat`: a cron expression in the user's local time ("0 9 * * 1" for every Monday at 9:00), with `base` and `fetch_first`. Leave out `after_threads`, `at` and `in_minutes` with it. A plain cron expression becomes a plain recurrence: "0 9 * * 1" is weekly, so it reads and edits like one. The proposal card says "Repeats: Dependency check · Every Monday at 9:00, first Mon 9:00" and offers **Confirm** and **Cancel**. Once confirmed, it's edited like any schedule. The tool result gives the schedule's id and first run. THREAD_GUIDANCE has a line on it, and still tells agents never to schedule with `cron`, `at` or `sleep`.

### UI

- **Sidebar:** the Scheduled group lists recurring schedules after scheduled threads, each with a repeat icon, its name, its next run ("Mon 9:00", "Today 18:30", "Off"), a missed or failed last run after that, and an on/off switch.
- **Details:** clicking one shows how it repeats, its time zone, the prompt, what runs start from, and its runs (the threads it started, with live status, newest first). It has **Run now**, **Skip next**, **Edit** and **Delete**.
- **New recurring schedule:** from the project tab's menu and ⌘K. It asks for a name, the repeat picker (Every day, Weekdays, Weekly with days, Every few hours, Monthly, Custom (cron)), the time, **Starts from** (a branch, the main branch by default), **Fetch first**, and a folder. The prompt is the thread composer, with `/` skills, model and effort, and its button saves.

### Wire

- Engine event: `recurringSchedulesChanged { projectId, schedules }`. Project item: `recurringSchedulesChanged { schedules }`.
- Agent events: `Schedule.recurring`, `ScheduleProposal.recurring` (a `RecurringPlan`), and `scheduleProposalResolved.recurringId`.
- Commands: `recurring_schedules`, `create_recurring_schedule`, `update_recurring_schedule`, `set_recurring_schedule_enabled`, `delete_recurring_schedule`, `run_recurring_now`, `skip_next_recurring_run`, with `RecurringRequest { title, prompt, recurrence, timeZone?, base?, fetchFirst, options, folderId? }`.

## 10. Problems a run reports

A run nobody watches can't tell anyone what's wrong in a reply they'll read in time, so scheduled and recurring threads (and every subagent) get one more tool, `report_problem { summary, details?, kind?: task | environment | tool }`. The note a run starts with (§4, and §9's run note) ends with a line saying so: no one watches it as it works, and a missing file, a credential that doesn't work or a tool that fails silently is reported with `report_problem`, then the work carries on where it can.

- It records `problemReported { report }` on the reporting agent: the summary (one line, at most 200 characters) and trimmed details. Like any event it's replayed on launch, so a run keeps its reports.
- It doesn't end the turn. The agent goes on, or stops if it can't go further.
- The transcript shows "Environment problem: …" with the details below it, and the sideline marks it. The sidebar marks the thread (its own and its subagents' reports count), a recurring schedule whose latest run reported one, and each such run in its runs list. The mark is amber, the color of "Needs you".
- The UI notifies when the report comes from a scheduled thread or a subagent of one. `Notification` hooks hear it as `problem`, which is how a runner with no window reaches someone.
- Plain threads don't get the tool: the user is there, and the agent tells them in its reply. The tool list never changes during a thread, so the prompt cache holds.

It's core, not an extension: the report is agent state (an event, a sidebar mark, a notification), which the extension API doesn't reach.
