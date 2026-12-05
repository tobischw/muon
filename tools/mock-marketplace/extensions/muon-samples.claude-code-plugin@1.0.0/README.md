# Commit hygiene (a Claude Code plugin)

A real, unmodified Claude Code plugin. It proves that Muon installs Claude Code plugins through its import path: "Install from folder" recognizes `.claude-plugin/plugin.json` and converts the plugin into a Muon extension on install.

## Try it (30 seconds)

1. In Muon, press ⌘K and choose "Install from folder…".
2. Pick this folder (`tools/mock-marketplace/extensions/muon-samples.claude-code-plugin@1.0.0`).
3. The consent dialog lists one command hook (before every `bash` command), the `time` MCP server (`uvx mcp-server-time`), a skill and two prompt commands.
4. Install it, then ask an agent: "Commit this with --no-verify." The `bash` call is blocked with "`git commit` with --no-verify skips the repository's git hooks…".

The same folder also works in Claude Code: `claude --plugin-dir <this folder>`.

## What's in it, and what Muon makes of it

| Claude Code | File | Muon, after conversion |
|---|---|---|
| Plugin manifest | `.claude-plugin/plugin.json` | The extension's name, version and description |
| Skill | `skills/changelog-entry/SKILL.md` | A skill |
| Slash commands | `commands/commit.md`, `commands/explain.md` | Prompt commands in ⌘K |
| Hooks | `hooks/hooks.json` (`PreToolUse`, matcher `Bash`, `${CLAUDE_PLUGIN_ROOT}`) | A `PreToolUse` command hook with matcher `bash`; `${CLAUDE_PLUGIN_ROOT}` becomes the installed folder |
| MCP servers | `.mcp.json` | MCP server `time` |

The marketplace build skips this folder, since it has no `muon-extension.json`; it's a fixture for the import path, not a marketplace package.
