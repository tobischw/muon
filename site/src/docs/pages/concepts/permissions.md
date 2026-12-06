# Permission modes

Each thread has a permission mode that says what its agents may do without asking. Reading files and searching never ask.

| Mode | Edits files | Runs commands |
|---|---|---|
| **Auto-allow** | Without asking | Without asking |
| **Auto-edit** | Without asking | Asks before commands that aren't read-only |
| **Ask** | Asks | Asks |

New threads use **Auto-allow** unless you change **Settings → Agents + Models → Default permissions**. Switch a thread's mode at any time from the picker under its message box.

Auto-allow is safe for more than it sounds, because every thread works on its own branch and worktree: it can't touch your checkout. It can still run any command as you, so use Auto-edit or Ask for work you'd rather watch.

## Answering a request

When an agent asks to run something, the thread waits and the request shows in the transcript:

- **Allow once** runs it this time.
- **Always allow** `pnpm test *` saves a rule for this project, so matching commands don't ask again.
- **Auto-allow** switches this thread to Auto-allow from now on.
- **Deny** refuses, and the agent is told.

Rules you save are kept per project, in `~/.muon/rules/`.

## Commands allowed everywhere

**Settings → Permissions → Always-allowed commands** lists commands any project may run without asking, either exact (`make lint`) or as a prefix (`pnpm test *`). A rule never matches a command that chains or redirects, like `make lint && rm -rf build`.

## Extra safety nets

- The built-in **Guardrails** extension blocks destructive shell commands and writes to secret files in every mode, and tells the agent why.
- **Stack presets** suggest rules for Node, Rust and Python projects.
- Changes to the project's shared memory always ask first, whatever the mode. See [Project memory](/docs/agents/memory).
