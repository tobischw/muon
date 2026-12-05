# Git commands

Three shell commands in the command palette (⌘K), under "Git":

- **Pull (fast-forward only)**: `git pull --ff-only` in the active thread's worktree. Never creates a merge commit.
- **Prune merged branches**: fetches with `--prune`, then deletes local branches already merged into the current one, keeping `main`, `master`, `develop`, the current branch and branches checked out in other worktrees. Asks first and shows the command.
- **Show log graph**: the last 40 commits as a graph.

Commands run only when you pick them; agents can't run them.

## Try it

1. Install **Git commands**.
2. Open a project that's a git repository and press ⌘K.
3. Type "Git: Show log graph". A toast shows the last line; "Show output" shows the whole graph.
