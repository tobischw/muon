# Ticket board

Every task list in the project on one kanban board: each active thread's (the `tasks` tool) and its subagents'. Columns are To do, In progress, Blocked and Done; Cancelled is behind a switch. Drag a card to change its status or its place in its own list; the agent sees your changes at its next step.

## Try it (30 seconds)

1. Start a thread and ask for something with a few steps, e.g. "Plan and add a dark mode toggle; keep a task list."
2. When the task list appears above the composer, click **Board** next to it. The board opens on this thread; click **All** to see every thread.
3. Drag a card from To do to Blocked. The agent is told about the change.
4. Switch **Status** to **Thread** for one swimlane per thread. Click a card to jump to where that task last changed in its thread.

The board is also in the dock's "+" menu and the empty dock ("Board"), and in ⌘K as "Show Board" and, with a thread open, "Board: Open board".

## How it works

- `board.html` is a thread-scoped panel: it reads the project's agents with `muon.agents.list`, their lists with `muon.agents.tasks`, and follows `muon.agents.onEvent` (the `tasks` event, and status events for new, renamed or finished threads). No polling.
- Each card carries its thread's color and title, and the subagent's name when the list is a subagent's. Filter by thread (All, This thread, or any threads) or by text. Grouping, the Done and Cancelled switches and collapsed lanes are remembered in `muon.storage`.
- A drag becomes `muon.agents.editTasks` operations on the card's own list. Cards can't move to another thread's lane or between another list's cards; the column shows a no-drop state instead. The logic is pure (`board.js`) and tested in `tools/mock-marketplace/test/demos/ticket-board.test.mjs`.
- Clicking a card calls `muon.ui.openAgent(agentId, { taskId })`.
- The **Board** button is a `taskListActions` contribution: Muon draws it next to every agent's task list and opens the panel with `params: { agentId }`.
- `main.js` registers "Open board" with `muon.commands.register`, shown in ⌘K while a thread is open.
- Styles and components come from the SDK (`muon.css`, `ui.js`).

Permissions: `agents:read` (to read task lists and open threads) and `agents:control` (to edit them).
