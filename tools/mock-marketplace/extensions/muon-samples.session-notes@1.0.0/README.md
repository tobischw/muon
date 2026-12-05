# Session notes

Gives your project a memory. When a thread finishes a turn, a short note of what it did goes to `.muon/notes/<date>-<thread>.md`, and every new thread starts with the latest notes as context.

## Try it (30 seconds)

1. Install **Session notes** from the Extensions tab.
2. In any project, ask an agent to make a small change, for example "Rename the `utils` folder to `lib`."
3. When it finishes, open `.muon/notes/` in the Files panel: there's a note with the agent's summary, the changed files and a diff stat.
4. Start a new thread and ask "What did we do recently?" It answers from the note.
5. For a fuller note, run ⌘K "Session notes: Write session notes". The agent adds "What changed", "Decisions" and "Follow-ups" above the generated block.

## What gets written

```markdown
# Session notes, thread 3f9c…

<!-- session-notes:auto -->
_Updated 2026-12-05T10:42:00.000Z by the session-notes hook._

## Summary
(the agent's last reply)

## Files changed
(git status --porcelain)

## Diff stat
(git diff --stat HEAD)
<!-- /session-notes:auto -->
```

Only the block between the markers is rewritten at the end of each turn, so anything above it (yours or the agent's) is kept. Commit `.muon/notes/` to share the history with your team, or add it to `.gitignore` to keep it local.

## Settings

| Key | Default | |
|---|---|---|
| `sessionNotes.inject` | `3` | How many of the newest notes a new thread starts with (at most about 6 KB). `0` turns it off. |

## How it works

- A `Stop` command hook runs `hooks/notes.mjs`, which writes the note in the thread's worktree. It never blocks the agent from finishing.
- A `SessionStart` command hook runs the same script, which prints `{"additionalContext": "…"}` with the newest notes.
- The "Write session notes" command is a prompt command: it sends the agent a message, and the agent edits the file with its normal tools.

Command hooks run as you, so they can already write in the worktree; the extension declares no `files:write` permission because that one is for code extensions' frames. The consent dialog lists both hooks and their command lines.
