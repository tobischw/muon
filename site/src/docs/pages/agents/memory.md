# Project memory

Agents can remember facts and preferences about a project, so you don't repeat yourself in every thread: "we use pnpm, not npm", "the API tests need the docker database running".

## Two kinds

| | Where it's kept | Who sees it |
|---|---|---|
| **Shared memory** | `MEMORY.md` at the project's root | Everyone with the repository, once you commit it |
| **Private memory** | `~/.muon/projects/<project>/memory.md` | Only you, on this Mac |

Both are given to every agent in the project at the start of each thread. In a [shared project](/docs/multiplayer/sharing), agents work for several people, so they get shared memory only; your private memory is kept and used again once it isn't shared.

## How agents use it

Say "remember that…" and the agent saves it with its `remember` tool; "forget that…" removes it. Agents also save lasting preferences you state, like "I prefer small commits", but not details of the task at hand. Secrets never go in memory.

- **Private memory** changes right away.
- **Shared memory** always asks you first, in every permission mode, since it changes a file others will read. Choose **Always allow** to stop the questions for this project.

## Editing it yourself

Open **Project overview** (right-click the project's tab). The **Shared memory** and **Private memory** sections list each entry, with **Add**, **Edit** and **Delete**.

## Instructions are different

Memory is for facts that accumulate. For standing instructions, agents also read:

- `CLAUDE.md` and `AGENTS.md` in the project, and `~/.claude/CLAUDE.md`.
- **Settings → Instructions → Custom instructions**, added to every agent in every project.
