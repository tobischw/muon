# Layout profiles

Panel layouts that suit a kind of work. Muon only suggests them: nothing changes until you apply one, and **Undo layout** puts your previous layout back.

| Profile | What changes | Suggested for projects with |
|---|---|---|
| Website | Browser beside the thread, Changes and Artifacts behind it | `vite.config.*`, `next.config.*`, `astro.config.mjs`, `svelte.config.js`, `nuxt.config.ts`, `angular.json` |
| Game | Terminal under the thread, Artifacts beside them | `project.godot`, a Unity project, `conf.lua` (LÖVE) |
| Backend / API | Terminal under the thread, Changes beside them | `go.mod`, `manage.py`, `pom.xml`, `build.gradle`, `openapi.yaml` |
| Review | Changes wide beside the thread | |
| Research / writing | Artifacts beside the thread, Project behind them | `mkdocs.yml`, `book.toml`, `_quarto.yml`, `main.tex` |
| Many agents | Two threads side by side, Processes below them | |

Threads always stay in the sidebar on the left.

## Where suggestions come from

- An agent suggests a profile, or a layout of its own, when the work calls for it: it started a dev server, a game loop is running, or it's reviewing changes.
- A new project tab whose layout you haven't changed gets the first profile whose files the project has.

A dot on the panels button at the end of the thread's tab strip shows a suggestion. Open the menu to apply it or pass on it. ⌘K → **Layout profiles…** applies any profile at any time.

Turn suggestions off with the **Layout suggestions** setting.

## Add your own

Any extension can contribute `layoutProfiles`. A profile's `spec` is a split tree of dock groups; see `docs/schemas/layout-spec.schema.json`.
