# Scheduled threads

A user can ask "after the UI refactor finishes, run a linter audit". Muon turns that into a **scheduled thread**: a real thread in the sidebar that hasn't started yet. It waits for its trigger, then runs its prompt like any other thread. Until then it makes no model calls. When nothing needs to run ("in 10 minutes, remind me to stretch"), the same scheduler holds a **reminder** instead (§8).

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

- Events: `scheduled`, `scheduleChanged`, `scheduleBlocked { reason }`, `scheduleFired { reason }`, `scheduleProposed { proposal }`, `scheduleProposalResolved { proposalId, threadId }`; for reminders, on the thread that set them: `reminderSet { reminder }`, `reminderFired { reminderId, message, reason }`, `reminderCancelled { reminderId }`.
- Commands: `schedule_thread { projectId, request }`, `update_schedule { threadId, edit }`, `cancel_schedule { threadId }`, `run_now { threadId }`, `resolve_schedule_proposal { proposalId, edit | null }`, `cancel_reminder { threadId, reminderId }`.

## 8. Reminders

"In 10 minutes, send me a notification to say hi" or "tell me when the refactor is done" needs no thread: nothing runs. The agent calls `schedule_reminder` instead, and the scheduler holds a **reminder**: a `message` and a `trigger` of the same conditions as a scheduled thread (`at`, `afterThreads`), judged by the same rules (§1).

- **Where it lives:** in the record of the thread whose agent set it (`threads/<id>.json`, `reminders`), announced with `reminderSet`. It comes back on launch with its thread, and one due while Muon was closed fires on the first look; one more than an hour late is blocked instead ("Its time, 18:10, passed while Muon was closed"). Deleting the thread deletes its reminders. Moving it to Done doesn't stop them.
- **No confirmation card.** The user asked for it in plain words and nothing runs, so it's set at once. The tool's result tells the agent when it fires.
- **Sidebar:** in the Scheduled group, after scheduled threads, with a bell, the message and "At 18:10" or "Waiting for UI refactor". Blocked ones show amber "Needs you" and the reason. Hovering shows Cancel; clicking opens the thread that set it.
- **When it fires:** the reminder is removed and `reminderFired` is emitted. The UI shows a notification with the message as its title and "Reminder" below (natively too, when Muon isn't focused), and the thread's transcript gets a quiet "Reminder: Hi" line. No model is called. A reminder that fired before the window connected (on launch) is announced when it does, once.
