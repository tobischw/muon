# What extensions do

Most of what Muon does beyond the agent loop comes from extensions: the providers, the themes, the skills agents use, the Cost guard panel. You can turn off the built-in ones, add others, and write your own.

## What an extension can add

An extension is a folder with a `muon-extension.json` manifest and the files it names. It can contribute:

| Kind | Examples |
|---|---|
| Skills and instructions | How to review code, how to write release notes, text added to agents' instructions |
| Writing styles | How replies, commits and docs should read |
| Providers and model profiles | A company proxy, local models, a mix of providers for smart models |
| Tools | MCP servers, and the provider's own web search and page reading |
| Hooks | Checks before or after an agent's tool calls, like blocking `rm -rf` |
| Permission presets | Rules to always allow for a kind of project |
| Commands | Entries in ⌘K, buttons by the composer and the task list |
| Settings | Their own section in Settings |
| Themes | Interface and editor colors |
| Panels and previews | Dock panels, sidebar views, viewers for file types, title bar items |
| Layout profiles | Panel arrangements for a kind of work |
| External agents | Agents elsewhere that you can @mention |

## What keeps them in bounds

- **Most extensions are data.** Muon draws and runs what they declare, in its own style.
- **UI code runs in sandboxed frames** and reaches Muon only through an API that checks the extension's permissions.
- **Tools run as separate processes** (MCP servers), never inside Muon.
- **You see what you're agreeing to.** Installing shows what the extension may do, in plain sentences, with the full command lines it runs. An update that asks for anything new asks again.
- **Projects can't install anything.** Opening a repository never runs code from it; a project can only recommend extensions.

## Claude Code setups

Muon reads what Claude Code uses, as it is:

- `CLAUDE.md` in the project and in `~/.claude`, and `AGENTS.md`.
- Skills in `.claude/skills` and `~/.claude/skills`, besides Muon's own `.muon/skills` and `~/.muon/skills`.
- MCP servers and hooks from `.mcp.json` and `.claude/settings.json`, once you approve them.
