# Worktrees and branches

In a git repository, each thread works on its own branch in its own folder, a git worktree. Your checkout, and the branch you have checked out, stay as they are until you merge.

## Where the work happens

| | |
|---|---|
| Branch | `muon/<thread-name>-<id>`, created from your checkout's current commit |
| Folder | `~/.muon/worktrees/<project>-<id>/<thread>-<id>` |

Muon only ever creates and changes branches that start with `muon/`, unless you ask it to name a thread's work with **Create branch…** in the [Git panel](/docs/workspace/git). Even then it never checks a branch out or moves someone else's.

With **Settings → Threads → Commit as they go** on (the default), agents commit their work on the thread's branch after each working step, and anything left over is committed when a turn ends. They don't push unless you ask, for example with the PR helper's **Open PR**.

## Reviewing and merging

Open the **Changes** panel for the thread in front. It lists changed files, and opens each as a diff.

- **Commit** commits what's uncommitted on the thread's branch, with a message you write.
- **Merge** merges the thread's branch (`git merge --no-ff`) into whatever branch your checkout has checked out.

Merge refuses when the thread has uncommitted changes ("Commit the thread's changes before merging") or when your checkout has uncommitted changes of its own. If the merge hits a conflict, it's aborted and nothing changes.

You can also merge by hand, like any branch:

```sh
git merge --no-ff muon/add-dark-mode-k3x9
```

## Cleaning up

When a thread moves to Done, its worktree folder is removed once everything in it is committed (**Settings → Threads → Clean up worktrees of done threads**). The branch and the thread's history stay, and reopening the thread brings the folder back.

To list and delete branches of threads you no longer need:

```sh
git branch --list 'muon/*'
git branch -d muon/add-dark-mode-k3x9
```

## Turning it off

**Settings → Threads → Separate worktrees** off makes new threads work directly in your checkout. Parallel threads can then step on each other, so it's best left on. Folders without git always work this way.
