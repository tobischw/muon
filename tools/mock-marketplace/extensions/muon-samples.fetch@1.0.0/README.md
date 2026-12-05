# Fetch

Runs the reference MCP fetch server (`uvx mcp-server-fetch`), which gives agents a `mcp__fetch__fetch` tool that downloads a URL and returns it as markdown. The tool is read-only, so it never asks for permission.

Needs [uv](https://docs.astral.sh/uv/) on your `PATH`. Without it, the extension shows the problem "needs uvx" and its tool isn't offered.

## Try it

1. Install uv (`brew install uv`), then install **Fetch**.
2. Start a new thread and ask: "Fetch https://example.com and tell me what the page says."
3. The transcript shows a `mcp__fetch__fetch` call and its result.
