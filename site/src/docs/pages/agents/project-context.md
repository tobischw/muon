# Project context

The project context is a short document about your project, written once by an agent and given to every thread. Agents start knowing the layout, the commands and the conventions, instead of exploring from scratch each time.

## How it's made

When you open a project, a context agent reads through it and writes the document in the background. You see "Project context ready" when it's done. After merges and big changes, it's updated from what changed, and running threads get a short note about it.

It's kept in `~/.muon/projects/<project>/context.json`, not in your repository.

## Seeing and editing it

Open **Project overview** (right-click the project's tab, or open the **Project** panel):

- **Edit** to change it by hand, then save.
- **Update now** to bring it up to date with recent changes.
- **Rebuild** to write it again from scratch.
- **Build context**, when there's none yet.

## Settings

In **Settings → Context**:

| Setting | Default | Does |
|---|---|---|
| Project context | On | Write a context document for each project. |
| Build automatically | On | Start the context agent when you open a project. Off: build it from the project overview yourself. |
| Update automatically | On | Update it after merges and big changes. Uses some tokens. |

With smart models on, building uses a mid-size model and updates a small one, never above the project's own model.
