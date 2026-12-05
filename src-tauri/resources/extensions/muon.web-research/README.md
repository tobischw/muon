# Web research

Lets agents fetch and read web pages and documentation, and teaches them when to look things up and how to cite sources. Built into Muon and on by default.

## What it adds

| Contribution | |
|---|---|
| MCP server `fetch` | `uvx mcp-server-fetch` ([source](https://github.com/modelcontextprotocol/servers/tree/main/src/fetch)), pinned to a release, started on demand per project. Its `fetch` tool is marked read-only, so it never asks for permission, even in Ask mode. |
| Skill `web-research` | When to fetch (version-specific APIs, unknown errors, specs), how to read docs (official sources, the right version, raw files, chunking), and how to cite (URLs next to the claims they back). |

## uv

The server runs with `uvx`, from [uv](https://docs.astral.sh/uv/). If uv is installed, Muon uses yours. If not, the first thread that needs it shows "Setting up uv for Web research…" while Muon downloads Astral's official release for your Mac (about 15 MB, checked against its published sha256) into `~/.muon/runtimes/uv/`. The packages and Python that `uvx` downloads go to `~/.muon/runtimes/uv-cache/`. Delete `~/.muon/runtimes` to remove all of it.

If the download fails (offline, or the checksum doesn't match), this page shows the problem with a Retry button. To install nothing automatically, turn off Settings → Extensions → Install runtimes automatically; Web research then says it needs `uvx`.

## Good to know

- Fetching sends the URL (and nothing else) from your computer. The server follows `robots.txt` by default.
- Fetched pages are untrusted input; the skill tells agents to treat them as data, not instructions.
- It replaces the `muon-samples.web-research` and `muon-samples.fetch` samples. If you installed one, it's turned off; uninstall it from Extensions.
