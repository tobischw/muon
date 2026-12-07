# Threads

A thread is one piece of work: a task, the agents doing it, its own git branch and its own history. Muon is built around running several at once without losing track of any.

## Why threads

One long chat can't hold a whole project. Each thread starts with a clean context, so the agent isn't carrying the last task's details around, and each one changes files on its own branch, so parallel work doesn't collide.

## What a thread has

- **An agent**, which may start [subagents](/docs/concepts/subagents) to split the work.
- **A branch and a worktree**, `muon/<name>-<id>`, so it never edits your checkout. See [Worktrees and branches](/docs/concepts/worktrees).
- **Checkpoints** at the end of every turn, to review or fork from. See [Checkpoints and forks](/docs/concepts/checkpoints).
- **A permission mode**: what it may do without asking. See [Permission modes](/docs/concepts/permissions).
- **A model and an effort**, which you can change at any point in the thread.

## Statuses

The sidebar shows each thread with its status:

| Status | Means |
|---|---|
| Working | An agent in the thread is running. |
| Waiting on you | It asked a question or wants to run something. It moves to the top of the sidebar. |
| Done | The last turn finished. |
| Failed | The last turn ended with an error. |
| Stopped | You stopped it. |

A thread counts as waiting when any of its agents is, subagents included.

## The sidebar

- **Folders.** Muon places new threads into folders with a short model call. Turn this off with **Settings → Threads → Group threads automatically**, or run ⌘K → **Auto-group threads** once. Threads you move yourself stay where you put them. In a [shared project](/docs/multiplayer/whats-shared), the folders are the same for everyone, and only the host groups threads.
- **Names.** Threads are named from what you asked, and renamed only when the subject changes. Rename one yourself and it keeps your name.
- **Pinned threads** stay at the top and are never moved to Done on their own. Pin from ⌘K → **Pin thread**.
- **Scheduled** threads wait for other threads or a time before they start. See [Scheduled threads and reminders](/docs/agents/scheduling).
- **Done** holds finished threads. See [Done](/docs/concepts/done).
- **Still running.** A small terminal mark on a stopped thread means something it started, like a dev server, still runs. Hover it for the ports. See [Processes and the terminal](/docs/agents/processes).
- **Hover cards.** Rest the pointer on a thread or subagent row for its card: how long it's been active, cost, tokens, tool calls and messages, with its subagents rolled in. A subagent's card also says which model smart models chose for it.

To find an old thread, press ⌘K and type: threads in every project are searched.

## Nothing is lost on quit

Everything that happens in a thread is written to an event log in `~/.muon/threads/`. When Muon opens, every thread comes back as you left it. A turn that was cut off by quitting or a crash says so and offers **Resume**.
