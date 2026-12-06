# Your first project

A project is a folder Muon works in. Each open project is a tab at the top of the window. With no project open, Muon shows the start page.

## Build something new

1. On the start page, under **Start a project**, describe what you want: "A small web app that tracks my reading list, with a page per book".
2. Optionally click **Name…** to choose the folder's name, or drop files onto the page to attach them.
3. Click **Create project**.

Muon creates the folder in `~/Projects` (change it in **Settings → Projects → Projects folder**), runs `git init` with an empty first commit on `main`, and starts the first thread right away. That first thread works in the folder itself, on `main`; later threads get their own branches.

## Open a folder you already have

Click **Open folder…** on the start page, press ⌘T, or use ⌘K → **Open folder…**. Projects you've opened before are under **Recent**.

- **A git repository** gets the full set: one branch and worktree per thread, checkpoints and forks. Your own checkout is never touched until you merge. See [Worktrees and branches](/docs/concepts/worktrees).
- **A folder without git** works too, but threads then edit the folder directly, with no branches, checkpoints or forks. To get them, run this in the folder first:

```sh
git init && git add -A && git commit -m "Start"
```

## What happens when a project opens

When you open a project for the first time, a context agent reads through it and writes a short document about it, which every thread starts with. It runs once in the background and shows "Project context ready" when it's done. See [Project context](/docs/agents/project-context).

If the folder has a `CLAUDE.md`, an `AGENTS.md` or skills in `.claude/skills`, agents use them as they are.

## Project menu

Right-click a project's tab for **Project overview** (its context document and memory), **Reset layout**, **Copy path** and **Reveal in Finder**. **Share…** is here too, and once the project is shared, **Multiplayer**. See [Sharing a project](/docs/multiplayer/sharing).
