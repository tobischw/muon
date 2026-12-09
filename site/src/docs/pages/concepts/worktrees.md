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

Merge asks the thread's agent to do the merge. It sends the agent a message, shown in the thread as yours, with the real branch names and your project's folder:

> Merge this branch into `main` yourself. The user clicked Merge, so this is them asking you to merge into their checkout at ~/code/app.
>
> 1. Commit any uncommitted work here.
> 2. Merge `main` into your branch here in your worktree and resolve any conflicts.
> 3. Run the project's checks if you know them, and fix what fails.
> 4. Run `git -C ~/code/app branch --show-current`. Merge only if it prints `main`: the user picked that branch.
> 5. Run `git -C ~/code/app status --porcelain --untracked-files=no`. Merge only if it prints nothing: anything it lists is the user's own work. Never commit, stash, discard or overwrite it; stop and say so.
> 6. Run `git -C ~/code/app merge --no-ff -m "Merge muon/add-dark-mode-k3x9" muon/add-dark-mode-k3x9`, the way Muon merges. If it conflicts, run `git -C ~/code/app merge --abort` so their checkout isn't left half-merged, and fix it on your branch instead.
> 7. Reply with the merge commit from `git -C ~/code/app rev-parse HEAD`.
>
> Don't force anything, rewrite history or touch any other branch: they're the user's. If you can't merge, say "Not ready:" and why.

If the agent is working, the message waits for its turn to end; it doesn't interrupt. The bar says **Merging into main…** with **Cancel**.

The merge is a plain `git merge --no-ff` with the message "Merge <branch>", so your history looks as it always has, and your git hooks run as they do for any merge. The agent's other work stays in its worktree.

The commands the message names for your checkout, exactly as written, run without asking during that turn, whatever the thread's permission mode, so you aren't asked to approve the merge you just clicked. Nothing else is loosened: any other command in your checkout, or the same ones at any other time, asks as usual.

When that turn ends, Muon checks whether the thread's branch is now part of your branch. If it is, the thread says "Merged into main", and Muon compares your other threads with your branch again and lets the project context catch up, as it did when it merged itself. Otherwise nothing changed in your checkout, and the bar says what's left, with **Ask again**:

| The bar says | Why |
|---|---|
| Still conflicts with main in 2 files | The agent couldn't resolve them |
| Not ready: the auth tests fail | What the agent said is in the way, such as your own uncommitted changes |
| Uncommitted changes left | Work in the thread's worktree isn't committed |
| The agent didn't merge it into main | It finished without merging, and didn't say why |

The pending merge is dropped, and the bar goes back to normal, when you click **Cancel**, when anyone sends the thread a message before the turn ends, or when the agent stops or fails. Cancel withdraws the message if it's still waiting, and stops the agent if it has started, since that turn's job was the merge. A pending merge is kept across a restart: Muon checks it once, and records the merge if the agent made it.

Agents know their work lands only once it's merged. They say when it's ready, and don't merge it themselves unless you ask.

Reminders stay quiet:

- Thread rows show a small merge mark while their branch has commits that aren't merged, in Done too.
- Moving such a thread to Done asks **Merge first?** once, with Merge or Done anyway. Merge keeps the thread out of Done while its agent merges it; Done keeps the branch either way.
- The Git panel counts finished threads that aren't merged.
- A finished thread that sat unmerged for a while gets one reminder (**Settings → Threads → Remind about unmerged threads**, 2 hours by default, 0 for none).

**Settings → Threads → When a thread finishes** chooses between **Ask to merge** (the default) and **Don't ask**, which leaves merging to the Changes panel. It only decides whether the bar offers Merge; a merge you ask for from anywhere shows **Merging into main…** either way. Earlier versions also offered "Merge automatically", which now reads as Ask to merge, and "Ask the agent to fix merge conflicts", which is gone: conflicts are always the agent's, as part of Merge.

In a shared project, only approvers can click Merge, Update or Cancel; everyone else sees "Waiting for someone to merge". The message to the agent counts as the approver's, like any message they send, and runs on the host, where the checkout is, as the thread's normal turn. Its git commands in the checkout run without asking only while whoever clicked is still an approver; otherwise they ask like any other command.

Threads on a remote runner merge straight away, as before: their agent can't reach the checkout on this Mac, so Muon fetches the branch here and merges it into your checkout itself, with the repository's hooks off.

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
