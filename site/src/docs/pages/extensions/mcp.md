# MCP servers

MCP servers give agents new tools: a database, an issue tracker, a design tool. Muon speaks the Model Context Protocol, and reads the same configuration Claude Code does.

## Adding a server

Open **Settings → MCP servers**, which applies to the project in front, and click **Add server**:

1. Paste a Claude Code snippet into **Paste a Claude Code snippet**, if the service's docs give you one. It fills in the rest.
2. Or choose **Command**, for a server Muon starts on this Mac, or **URL**, for one running elsewhere.
3. Choose where it applies: **This project**, which writes the project's `.mcp.json`, or **All projects**.
4. Secrets such as API tokens are kept in `~/.muon/config.json`, not in the file.

**Import from Claude Code** copies the servers you set up for Claude Code in `~/.claude.json`. It shows only when there are some to import.

## Servers that come with a project

A project's `.mcp.json` and `.claude/settings.json` can declare servers. Since those come from the repository, each one shows **Needs approval** in Settings and doesn't start until you approve it.

## Asking an agent

Say "connect Linear" or "add the Postgres MCP server for this project". The built-in **MCP setup** skill teaches agents to find the official install line and pick the right settings. The agent then proposes the server as a card in the transcript: **Add**, **Edit** or **Cancel**. No permission mode adds a server without you.

## Servers from extensions

Extensions can bring MCP servers too; the built-in **Web research** does. When a server needs `uv` or Node and you don't have them, Muon downloads the official release the first time.
