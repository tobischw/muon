# The Git panel

The **Git** panel shows a project's branches: the threads', your local ones and the remote ones, each with its history and how it compares with the default branch. Open it from the activity bar, or ⌘K → **Show Git**.

It only reads, except for what you ask for: **Fetch**, **Create branch…** and **Update all threads**. It never checks out a branch or changes your checkout.

## Branches

The header shows your checkout: its branch and whether it has uncommitted changes. Beside it, **Fetch** runs `git fetch` so remote branches are current.

Under it, a line counts finished threads whose work isn't merged into your branch yet. When your branch has moved on, **Update all threads** brings its new commits into every finished thread that can take them without conflicts, each in its own worktree ([Merging work](/docs/concepts/worktrees#merging-work)).

Below, branches are grouped as **Threads**, **Local** and **Remote**, the default branch first, then the most recently committed. Each row has its last commit, when it was made, and how far it's ahead (↑) or behind (↓) the default branch. A thread's branch shows the thread's title and status; double-click it to open the thread.

Search by branch name, commit message or thread title. Click a group's title to fold it.

## A branch

Click a branch to see:

- **History**: its commits, newest first. Click one for the files it changed, and a file for its diff. **Show older commits** loads more.
- **Compare**: the branch against the default branch, or any other you pick, as a pull request would show it: how many commits it's ahead and behind, and the files it changed.

The **…** menu has **Open thread**, **Create branch…**, **New thread from this branch…** and **Copy name**.

## Create branch

A thread works on its own `muon/` branch. To share its work under a name people can use, like `feature/fix-login-redirect`, choose **Create branch…** on the thread's branch in the Git panel, or in the thread's menu.

1. Check the name. It starts as `feature/` plus the thread's title, and steps past names already taken.
2. Choose where it goes: **Push to origin** (on by default), **Also make it on this Mac**, or both.
3. Click **Push** (or **Create**, for a local branch only).

The branch points at the thread's latest commit. The safety rules:

- **Nothing is checked out.** Your checkout stays on its branch, and the thread keeps working on its own.
- **Pushing is your go-ahead.** Nothing goes to origin until you click **Push**. The dialog reminds you that pushing shares it with everyone who can see origin.
- **Someone else's branch is never moved.** A name that already exists is refused, unless this thread made it. Then Muon asks before moving it to the thread's latest commit.
- **`muon/` names are Muon's own** and can't be used.

The [PR helper](/docs/extensions/bundled) uses the same dialog when it opens a pull request.

## New thread from this branch

**New thread from this branch…** starts a thread whose worktree begins where that branch is now: a teammate's branch, a release branch, or one fetched from a remote. Write its first message and click **Start thread**. It works on its own `muon/` branch, as every thread does. See [Worktrees and branches](/docs/concepts/worktrees).
