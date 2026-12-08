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
| Uncommitted changes not on main | **Commit and merge** |
| Conflicts with main in 2 files | **Merge**: the agent resolves them first |
| main has 2 new commits | **Update**, when there's nothing to merge but your branch moved on |

**Not yet** hides the bar until something changes. Muon never merges on its own: work reaches your branch only when you click **Merge** or **Commit and merge**.

### What Merge does

Merge goes through the thread's agent. It sends the agent a message, shown in the thread as yours:

> Get this ready to merge into `main`: commit any uncommitted work, merge `main` into your branch here in your worktree, resolve any conflicts, and run the project's checks if you know them, fixing what fails. Don't touch the project's own checkout: Muon merges once you're done. If something is still in the way, say "Not ready:" and what.

If the agent is working, the message waits for its turn to end; it doesn't interrupt. The bar says **Preparing the merge…** with **Cancel**.

When that turn ends, Muon looks at the branch again. If it's ahead of yours, nothing conflicts, nothing is uncommitted and the agent didn't say it isn't ready, Muon merges it itself: `git merge --no-ff` into whatever branch your checkout has checked out, with your git hooks. You already asked by clicking, so there's no second click, and the thread says "Merged into main". The agent only ever works in its own worktree; the one change to your checkout is Muon's merge, which refuses when your checkout has uncommitted changes of its own.

Otherwise nothing is merged, and the bar says what's left:

| The bar says | What it offers |
|---|---|
| Still conflicts with main in 2 files | **Ask again** |
| Not ready: the auth tests fail | **Ask again**, **Merge anyway** |
| Uncommitted changes left | **Ask again**, **Merge anyway** when there are commits to merge |

**Merge anyway** merges what's committed now, without asking the agent. It's never offered with conflicts, and refuses them: Muon never starts a merge into your checkout that would conflict, and with a git too old to predict conflicts (before 2.38), one that meets them is undone.

The pending merge is dropped, and the bar goes back to normal, when you click **Cancel**, when anyone sends the thread a message before the turn ends, or when the agent stops or fails. Cancel withdraws the message if it's still waiting; an agent already at work carries on, but nothing is merged. A pending merge is kept across a restart: if its turn had ended, Muon checks it once and merges only if it's ready; if Muon closed during the turn, it's dropped.

Agents know their work lands only once it's merged. They say when it's ready, and don't merge it themselves unless you ask.

Reminders stay quiet:

- Thread rows show a small merge mark while their branch has commits that aren't merged, in Done too.
- Moving such a thread to Done asks **Merge first?** once, with Merge or Done anyway. Merge keeps the thread out of Done while its agent gets it ready; Done keeps the branch either way.
- The Git panel counts finished threads that aren't merged.
- A finished thread that sat unmerged for a while gets one reminder (**Settings → Threads → Remind about unmerged threads**, 2 hours by default, 0 for none).

**Settings → Threads → When a thread finishes** chooses between **Ask to merge** (the default) and **Don't ask**, which leaves merging to the Changes panel. It only decides whether the bar offers Merge; a merge you ask for from anywhere shows **Preparing the merge…** either way. Earlier versions also offered "Merge automatically", which now reads as Ask to merge, and "Ask the agent to fix merge conflicts", which is gone: conflicts are always the agent's, as part of Merge.

In a shared project, only approvers can click Merge, Update or Cancel; everyone else sees "Waiting for someone to merge". The message to the agent counts as the approver's, like any message they send, and runs on the host as the thread's normal turn. Muon merges at the end only if whoever clicked is still an approver; if not, the bar says so and another approver can click.

Threads on a remote runner merge straight away, as before: the branch is fetched to this Mac and merged into your checkout with the repository's hooks off, since the remote agent can't see your checkout's branch to prepare the merge.

### Keeping threads up to date

Threads branch from your checkout when they start, so while they work, your branch moves on. **Update** asks the thread's agent to bring its new commits in: to merge your branch into its own (or rebase onto it), in its worktree, resolve any conflicts and run the project's checks. Your checkout isn't touched, and it's always your click. **Settings → Threads → Update threads by** picks merging (the default, which keeps the thread's commits and checkpoints as they are) or rebasing. The Git panel's **Update all threads** asks every finished thread that's behind.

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
