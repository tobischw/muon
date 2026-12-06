# Settings

Open Settings with ⌘, or the gear at the foot of the activity bar. Every setting has a short description of what it does, right where you change it.

## Sections

| Group | Sections |
|---|---|
| Agents | Agents + Models, Providers, External agents, Instructions, Context, Writing, Permissions, Tools, Multiplayer |
| Connections | MCP servers, Runners |
| Workspace | Threads, Projects, Browser |
| Interface | Appearance, Editor, Notifications |
| Muon | Updates |
| Extensions | Marketplace, then a section for each extension with settings |

## Where they're saved

All settings are in `~/.muon/settings.json`, shown at the top of Settings with **Copy path** and **Edit settings.json**. You can also edit the file directly.

API keys and tokens are never in `settings.json`. They're in `~/.muon/config.json`, readable only by you.

A few things are kept per project rather than in settings: the model new threads use, which extensions are on for the project, the commands you've always allowed, and the project's own `.mcp.json`.

## Settings worth knowing

| Setting | Key | Default |
|---|---|---|
| Default model | `agent.defaultModel` | The first provider's preferred model |
| Default permissions | `agent.defaultMode` | Auto-allow |
| Smart models | `agent.smartModels` | On |
| Visual progress | `agent.visualProgress` | On |
| Separate worktrees | `threads.useWorktrees` | On |
| Commit as they go | `threads.autoCommit` | On |
| Move idle threads to Done | `threads.autoArchiveAfterHours` | 24 |
| Projects folder | `projects.root` | `~/Projects` |
| Theme | `appearance.theme` | Follow the system |
| Text size | `appearance.fontSize` | 15 |
| Open links in | `links.openIn` | Muon |
| Shared projects | `multiplayer.enabled` | Off |

## Appearance

**Settings → Appearance** has light, dark or system, color themes (more from extensions), the interface font and text size, and code size. ⌘K → **Color theme…** previews themes live.
