# Layout profiles

Panel layouts that suit a kind of work. Muon only suggests them: nothing changes until you apply one, and **Undo layout** puts your previous layout back.

| Profile | What changes | Suggested for projects with |
|---|---|---|
| Website | Browser beside the thread, Source control and Artifacts behind it | `vite.config.*`, `next.config.*`, `astro.config.mjs`, `svelte.config.js`, `nuxt.config.ts`, `angular.json` |
| Game | Terminal under the thread, Artifacts beside them | `project.godot`, a Unity project, `conf.lua` (LÖVE) |
| Backend / API | Terminal under the thread, Source control beside them | `go.mod`, `manage.py`, `pom.xml`, `build.gradle`, `openapi.yaml` |
| Review | Source control wide beside the thread | |
| Research / writing | Artifacts beside the thread, Project behind them | `mkdocs.yml`, `book.toml`, `_quarto.yml`, `main.tex` |
| Many agents | Two threads side by side, Processes below them | |

Threads always stay in the sidebar on the left.

## Where suggestions come from

- An agent suggests a profile, or a layout of its own, when the work calls for it: it started a dev server, a game loop is running, or it's reviewing changes.
- A new project tab whose layout you haven't changed gets the first profile whose files the project has.
- In a shared project, someone who applied a layout can suggest it to everyone with **Suggest to everyone**.

An agent's or a person's suggestion shows as a note with a small picture of the layout, **Apply**, **Preview** and **Dismiss**, and stays as a line in the thread, with **Apply**, for later. Until you answer it, the thread's row and the panels button at the end of its tab strip are marked. A profile the project's files point at shows only on the panels button. Each person applies a suggestion or not for their own window. ⌘K → **Layout profiles…** applies any profile at any time.

Turn suggestions off with the **Layout suggestions** setting.

## Add your own

Any extension can contribute `layoutProfiles`. A profile's `spec` is a split tree of dock groups; see `docs/schemas/layout-spec.schema.json`.
