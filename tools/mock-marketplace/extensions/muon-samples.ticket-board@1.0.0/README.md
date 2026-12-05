# Ticket board

The active thread's task list (the `tasks` tool) as a kanban board: To do, Doing, Blocked and Done. Drag cards between columns or reorder them, add and remove tasks; the agent sees your changes at its next step.

## Try it (30 seconds)

1. Install **Ticket board** from the Extensions tab.
2. Start a thread and ask for something with a few steps, e.g. "Plan and add a dark mode toggle; keep a task list."
3. ⌘K "Ticket board: Show board". Cards appear as the agent writes its list and move as it works.
4. Drag a card from To do to Blocked, or add "Write a test" at the top. The agent is told about the change.

## How it works

- `board.html` is a panel scoped to the thread: it follows the active thread like Files and Changes.
- It reads the list with `muon.agents.tasks(threadId)`, refreshes on the `tasks` agent event, and turns each drag into `muon.agents.editTasks` operations (`board.js`, tested in `test/demos/ticket-board.test.mjs`).
- Components come from the SDK's `ui.js` (`<muon-status>`, `<muon-button>`, `<muon-input>`) and `muon.css`.

Permissions: `agents:read` (to read task lists) and `agents:control` (to edit them).
