# PR helper

Opens a GitHub pull request from a thread. The agent reads the branch's diff, writes the title and description, pushes the work to a branch named for the thread, and creates the PR with the `gh` CLI. Built into Muon and on by default.

## Setup

It uses the GitHub CLI: `brew install gh`, then `gh auth login`. Without it, nothing breaks: the panel and the status command say what's missing and how to fix it, and Open PR tells the agent to stop and say the same.

## Branches

A thread works on its own `muon/<slug>-<id>` branch, which is Muon's. A pull request comes from a branch named for the work instead, like `feature/fix-login-redirect`, made from the thread's title. It's pushed to origin and becomes the branch the thread tracks, so later pushes, `gh` and the panel all find it. If the thread already tracks a branch (you made one, or named one), that one is used.

Nothing is checked out and no local branch is made. A name that's already taken on origin is never reused unless this thread made it.

## Commands

| Command | Kind | What it does |
|---|---|---|
| Open PR | prompt (composer button) | Sends the agent step-by-step instructions to describe the work, push it to a branch named for the thread, and open the PR, or update an existing one's description. |
| Create branch | prompt | Has the agent name a branch for the thread's work, ask you to confirm the name, and push it. |
| Show PR status and checks | shell | `gh pr checks`, then a one-line summary from `gh pr view`. Runs in the thread's worktree. |
| Push to the shared branch | shell, asks first | Pushes new commits to the branch the thread tracks. Fast-forward only. |
| Show pull request | panel | Opens the Pull request panel. |

Shell commands run only when you pick them; agents can't call them. The prompts tell the agent to take `{{thread.title}}`, which Muon fills in with the thread's title.

## In the thread list

- A thread with an open pull request (drafts included) shows a pull request mark on its row. The panel sets it whenever it looks, so it's as current as the last time the panel showed that thread.
- **Open PR** is in a thread's right-click menu while the thread has its own branch and isn't in Done. It sends the same instructions as the composer button, to that thread.

## Pull request panel

⌘K "PR helper: Show pull request" opens a panel that follows the active thread.

- Before a pull request exists, the panel shows the branch route, base branch selector, commit and diff summary, expandable commits and files list, and a Create PR form with Markdown preview, draft mode, direct creation, and "Open with agent".
- Creating directly first asks for the branch in Muon's Create branch dialog (the name comes from the thread's title; you can change it), which pushes it once you agree. "Create branch…" opens the same dialog on its own.
- After a pull request exists, the panel shows its state, review decision, diff summary, description, and clickable status checks.

Refresh re-runs git and `gh` in the thread's worktree (the `shell` permission). The dialog is Muon's `muon.createBranch` command, which any extension with `shell` can open.

It replaces the `muon-samples.pr-helper` sample. If you installed that, it's turned off; uninstall it from Extensions.
