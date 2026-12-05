# PR helper

Opens a GitHub pull request from a thread. The agent reads the branch's diff, writes the title and description, pushes, and creates the PR with the `gh` CLI. Built into Muon and on by default.

## Setup

It uses the GitHub CLI: `brew install gh`, then `gh auth login`. Without it, nothing breaks: the panel and the status command say what's missing and how to fix it, and Open PR tells the agent to stop and say the same.

## Commands

| Command | Kind | What it does |
|---|---|---|
| Open PR | prompt (composer button) | Sends the agent step-by-step instructions to describe, push and open the PR, or update an existing one's description. |
| Show PR status and checks | shell | `gh pr checks`, then a one-line summary from `gh pr view`. Runs in the thread's worktree. |
| Push this branch | shell, asks first | `git push -u origin HEAD` in the thread's worktree. |
| Show pull request | panel | Opens the Pull request panel. |

Shell commands run only when you pick them; agents can't call them.

## Pull request panel

⌘K "PR helper: Show pull request" opens a panel that follows the active thread: the branch's pull request, its state and review decision, and each check with a status glyph. Refresh re-runs `gh pr view` in the thread's worktree (the `shell` permission); with no pull request yet, it offers "Open PR".

It replaces the `muon-samples.pr-helper` sample. If you installed that, it's turned off; uninstall it from Extensions.
