# Done

Done is where finished threads go, so the sidebar shows what's still in play.

## Moving a thread to Done

- After a turn, the thread asks "Done with this thread?" Choose **Move to Done**, or **Not yet**.
- From ⌘K: **Move thread to Done**, or from the thread's menu.
- On its own: a finished thread with no activity for 24 hours moves to Done. Change the hours in **Settings → Threads → Move idle threads to Done**, or set 0 to turn it off. Pinned threads never move on their own.

Muon may also offer to move several finished threads at once.

## What changes

The thread moves to the **Done** group at the bottom of the sidebar. Its history, branch and checkpoints stay. Its processes keep running: if a dev server it started is still up, its row shows a small terminal mark there too, and the [Processes panel](/docs/agents/processes) can stop it. Hover a row in Done for the same card as any thread. With **Clean up worktrees of done threads** on (the default), its worktree folder is removed once everything in it is committed.

## Bringing one back

Open it from Done and click **Reopen** on its banner, or use ⌘K → **Reopen thread**. Its worktree comes back if it was removed, and you carry on where you left off.

A scheduled thread that's still waiting doesn't fire while it's in Done.
