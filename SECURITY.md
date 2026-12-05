# Security

Muon runs AI agents that execute commands and edit files on your machine, so we take reports
seriously.

## Reporting a vulnerability

Please report it privately through GitHub: **Security → Report a vulnerability** on
[github.com/tobischw/muon](https://github.com/tobischw/muon/security/advisories/new). Don't open a
public issue.

Include what an attacker controls (a repository, an extension, an MCP server, a web page, an
external agent, a remote runner), what they get, and steps to reproduce. We'll acknowledge it
within a few days.

## Supported versions

Only the latest release gets fixes. Muon updates itself; Settings → Updates shows your version.

## Updates are signed

Installed copies accept an update only if it's signed with Muon's release key. Its public half is
`plugins.updater.pubkey` in `src-tauri/tauri.conf.json`.
