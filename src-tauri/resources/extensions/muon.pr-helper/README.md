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

⌘K "PR helper: Show pull request" opens a panel that follows the active thread.

- Before a pull request exists, the panel shows the branch route, base branch selector, commit and diff summary, expandable commits and files list, and a Create PR form with Markdown preview, draft mode, direct creation (`git push` + `gh pr create`), and "Open with agent".
- After a pull request exists, the panel shows its state, review decision, diff summary, description, and clickable status checks.

Refresh re-runs git and `gh` in the thread's worktree (the `shell` permission).

It replaces the `muon-samples.pr-helper` sample. If you installed that, it's turned off; uninstall it from Extensions.
