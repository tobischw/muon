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

## Set by your organization

Your organization's IT can set settings for every Mac with a [managed settings file](/docs/multiplayer/teams#managed-settings), read when Muon starts. Its values are defaults you can still change, except the ones it locks: those show a lock and "Set by your organization", and can't be changed here or in `settings.json`. It never holds keys or tokens.

## Kept per project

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
| When a thread finishes | `threads.whenFinished` | Ask to merge |
| Ask the agent to fix merge conflicts | `threads.fixConflicts` | On |
| Remind about unmerged threads | `threads.mergeReminderHours` | 2 |
| Move idle threads to Done | `threads.autoArchiveAfterHours` | 24 |
| Projects folder | `projects.root` | `~/Projects` |
| Theme | `appearance.theme` | Follow the system |
| Text size | `appearance.fontSize` | 15 |
| Open links in | `links.openIn` | Muon |
| Shared projects | `multiplayer.enabled` | Off, until you first share or join |

## Appearance

**Settings → Appearance** has light, dark or system, color themes (more from extensions), the interface font and text size, and code size. ⌘K → **Color theme…** previews themes live.
