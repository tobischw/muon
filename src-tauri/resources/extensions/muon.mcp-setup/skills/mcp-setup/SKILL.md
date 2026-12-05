---
name: mcp-setup
description: Find and add an MCP server with add_mcp_server, then check it works. Use when the user asks to connect a service or tool (Linear, GitHub, Sentry, a database, a browser) or a task needs a capability no current tool has.
---

# Adding an MCP server

`add_mcp_server` proposes a server; the user sees exactly what will run, types any secrets, and adds, edits or cancels it. Nothing runs before they add it.

## Find the install line

1. Look for the official server in the service's own documentation ("MCP", "Model Context Protocol", "AI integrations"). Many services host one at a URL such as `https://mcp.linear.app/mcp`.
2. If there's no official one, say so and ask before proposing a community server. Name its source (repository, maintainer) so the user can judge it.
3. Copy the command, package name and URL exactly from the docs. Never guess a package name or URL; if you can't find it, ask.
4. If a server with that name already exists (the tool says so), reuse it rather than adding another.

## Local or hosted

- **Hosted (http)**: `{"type": "http", "url": "…"}`, with `headers` if the docs say so. Prefer it when the service offers one: nothing to install. SSE servers (`"type": "sse"`) aren't supported.
- **Local (stdio)**: `{"command": "npx", "args": ["-y", "@scope/server"], "env": {…}}` or `{"command": "uvx", "args": ["package"]}`. It runs on the user's computer, in the project folder. Pin the version the docs show if they show one.

## Secrets

Tokens, API keys and passwords never go in your proposal. Write `${secret:NAME}` as an env or header value, for example `"Authorization": "Bearer ${secret:LINEAR_TOKEN}"`, and tell the user where to create the token. Never put a secret in `args` or the URL. If the server signs in through the browser (OAuth) instead, it needs no secret.

## Scope

- `project`: written into the project's `.mcp.json`, which teammates see if it's committed. Use it for servers the repository needs (its database, its issue tracker).
- `allProjects`: only for this user, in every project. Use it for personal tools.

Ask if it isn't clear.

## After it's added

Its tools arrive with the user's next message, named `mcp__<name>__<tool>`; you can't call them in the same turn. Say so, and when the user replies, check that it works by calling one harmless read-only tool (list projects, whoami, a simple query). If it fails, read the error: a missing binary (`npx`, `uvx`), a wrong token, or a wrong URL. Settings → MCP servers shows each server's state and its last output.
