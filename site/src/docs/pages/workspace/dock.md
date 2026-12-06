# The dock and panels

Everything in a project's window is a panel in the dock: threads, files, changes, terminals, the browser. Drag them anywhere to make the layout you want.

## Tabs at the top

The tabs along the title bar are your open projects, plus **Settings** and **Extensions** when they're open. ⌘1 to ⌘9 switch between them and ⌘W closes one. Right-click a tab to pin it, move it, close others, or for a project's own menu.

## Panels

| Panel | Shows |
|---|---|
| Threads | The project's threads, scheduled work and Done |
| A thread | One thread's transcript and composer |
| Files | The thread's worktree, with a code editor |
| Changes | What the thread changed, with **Commit** and **Merge** |
| Git | The project's branches, history and comparisons. See [The Git panel](/docs/workspace/git) |
| Search | Search across the code (⌘⇧F) |
| Artifacts | The thread's artifacts, as a list or a gallery |
| Processes | Agents' processes and your terminals, with their output |
| Terminal | Your shell, in the thread's folder. See [Processes and the terminal](/docs/agents/processes) |
| Browser | A browser tab |
| Project | The project overview: context and memory |
| Multiplayer | Sharing the project, and who's in it once shared |

Extensions add panels of their own, like Cost guard's **Spend** or the Ticket board.

## Arranging them

- Drag a panel's tab to another group, or to an edge to split.
- Each group's panels button (top right) shows a menu to open any panel in it, and **Layout profiles…**.
- With every panel closed, the empty dock offers the panels to open.
- ⌘K opens any panel by name: "Show Changes", "Show Git", or "New terminal" for another shell.

Files and artifacts open in preview tabs first: a single click shows it, and the next one replaces it. Double-click the tab, or start using it, to keep it.

Panels that belong to an agent close when you delete that agent's thread.

## Getting back to the default

⌘K → **Reset layout**, or right-click the project's tab → **Reset layout**. To try a layout made for a kind of work, see [Layouts](/docs/workspace/layouts).
