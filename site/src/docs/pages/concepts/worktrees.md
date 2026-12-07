# Worktrees and branches

In a git repository, each thread works on its own branch in its own folder, a git worktree. Your checkout, and the branch you have checked out, stay as they are until you merge.

## Where the work happens

| | |
|---|---|
| Branch | `muon/<thread-name>-<id>`, created from your checkout's current commit |
| Folder | `~/.muon/worktrees/<project>-<id>/<thread>-<id>` |

Muon only ever creates and changes branches that start with `muon/`, unless you ask it to name a thread's work with **Create branch…** in the [Git panel](/docs/workspace/git). Even then it never checks a branch out or moves someone else's.

With **Settings → Threads → Commit as they go** on (the default), agents commit their work on the thread's branch after each working step, and anything left over is committed when a turn ends. They don't push unless you ask, for example with the PR helper's **Open PR**.

## Merging work

A thread's work reaches your branch only when it's merged. Muon keeps track of each thread's branch against the branch your checkout is on, and says when there's something to do. It looks again when a turn ends, after every merge, and when your branch moves, whether another thread merged or you committed. It never touches your checkout to find out: conflicts are predicted with `git merge-tree`, which needs git 2.38 or newer.

When a thread finishes with work that isn't merged, a bar above the composer says so, with the real branch name:

| The bar says | What it offers |
|---|---|
| 3 commits not on main | **Merge** and **Review changes**, which opens the Changes panel |
| Uncommitted changes not on main | **Commit and merge**, with the thread's title as the message |
| Conflicts with main in 2 files | **Ask the agent to fix**, when Muon didn't ask it already (see below) |
| The agent couldn't resolve conflicts with main in 2 files | **Ask the agent to fix**, to have it try again |
| main has 2 new commits | **Update**, when there's nothing to merge but your branch moved on |

**Not yet** hides the bar until something changes. **Merge** runs `git merge --no-ff` into whatever branch your checkout has checked out, with your git hooks. It refuses when your checkout has uncommitted changes of its own. Muon never merges on its own: work reaches your branch only when you click **Merge** or **Commit and merge**.

Agents know their work lands only once it's merged. They say when it's ready, and don't merge it themselves unless you ask.

### Conflicts

When a thread's work would conflict with your branch, Muon asks the thread's agent to resolve the conflicts. That happens when a turn ends with conflicts predicted, and when **Merge** or **Update** runs into them. Conflicts that appear while a thread sits finished, because your branch moved, wait for you: the bar offers **Ask the agent to fix**. The thread shows one quiet line, "Conflicts with main in 2 files: asked the agent to resolve them", and the agent gets a turn: it merges your branch into its own, in its worktree, resolves every conflict, runs the project's checks if it knows them, and commits. Your checkout isn't touched: a merge that would conflict doesn't start, and with a git too old to predict conflicts (before 2.38), one that meets them is undone first. If the agent is busy, the request waits for its turn to end.

When the agent's turn ends and the conflicts are gone, the bar offers **Merge** again, and you merge. If they're still there, the bar says the agent couldn't resolve them and keeps **Ask the agent to fix**. Muon asks on its own once for each state of your branch, so it never goes round in circles; it asks again only when your branch moves on, or when you click.

To resolve conflicts yourself, turn off **Settings → Threads → Ask the agent to fix merge conflicts**. The bar then shows the conflicts with **Ask the agent to fix**, for when you'd like the agent to after all.

Reminders stay quiet:

- Thread rows show a small merge mark while their branch has commits that aren't merged, in Done too.
- Moving such a thread to Done asks **Merge first?** once, with Merge or Done anyway. Done keeps the branch either way.
- The Git panel counts finished threads that aren't merged.
- A finished thread that sat unmerged for a while gets one reminder (**Settings → Threads → Remind about unmerged threads**, 2 hours by default, 0 for none).

**Settings → Threads → When a thread finishes** chooses between **Ask to merge** (the default) and **Don't ask**, which leaves merging to the Changes panel. Earlier versions also offered "Merge automatically"; that choice now reads as Ask to merge. With Don't ask, Muon doesn't ask the agent about conflicts when a turn ends, only when Merge or Update runs into them.

In a shared project, only approvers merge and update; everyone else sees "Waiting for someone to merge". Collaborators and up can **Ask the agent to fix**, as they can send it a message. Conflict requests run on the host, as the thread's normal turn.

### Keeping threads up to date

Threads branch from your checkout when they start, so while they work, your branch moves on. **Update** brings its new commits into a thread's branch, in the thread's own worktree; your checkout isn't touched. It's always your click. The agent hears about it before its next step. **Settings → Threads → Update threads by** picks merging (the default, which keeps the thread's commits and checkpoints as they are) or rebasing. If updating would conflict, it's undone and the conflicts go to the agent, as above. The Git panel's **Update all threads** updates every finished thread that can be.

The **Changes** panel shows what merging would bring: the thread's own work since it started, without what it brought in from your branch.

You can also merge by hand, like any branch:

```sh
git merge --no-ff muon/add-dark-mode-k3x9
```

## Cleaning up

When a thread moves to Done, its worktree folder is removed once everything in it is committed (**Settings → Threads → Clean up worktrees of done threads**). The branch and the thread's history stay, and reopening the thread brings the folder back.

Deleting a thread deletes its branch too, and says first if it has commits that aren't merged.

To list and delete branches of threads you no longer need:

```sh
git branch --list 'muon/*'
git branch -d muon/add-dark-mode-k3x9
```

## Turning it off

**Settings → Threads → Separate worktrees** off makes new threads work directly in your checkout. Parallel threads can then step on each other, so it's best left on. Folders without git always work this way.
