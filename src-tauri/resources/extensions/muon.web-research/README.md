# Web research

Lets agents search the web and read pages through your model provider, and teaches them when to look things up and how to cite sources. Built into Muon and on by default.

## What it adds

| Contribution | |
|---|---|
| Provider tools `webSearch`, `webFetch` | The provider's own web search and page reading, where it has them (below). Searches show in the transcript as "Searched: …" with the pages found; the pages an answer cites are linked under it. |
| MCP server `fetch` | `uvx mcp-server-fetch` ([source](https://github.com/modelcontextprotocol/servers/tree/main/src/fetch)), pinned to a release, for threads whose provider can't read pages itself. Its `fetch` tool asks for permission like any other tool that reaches the network, so in Ask mode you see each URL before it's read. |
| Skill `web-research` | When to search (version-specific APIs, unknown errors, anything recent), how to read docs (official sources, the right version, raw files), and how to cite (URLs next to the claims they back). |
| Settings | Searches per turn (5 by default), and sites to keep to or leave out. |

## Which providers

| Provider | Web search | Reading pages |
|---|---|---|
| Anthropic | `web_search` (the dynamic-filtering version on Claude 4.6 and later) | `web_fetch` |
| OpenAI | `web_search` (Responses API) | `fetch` |
| Google Gemini (3 and later) | Grounding with Google Search | URL context |
| Amazon Bedrock, OpenRouter, local servers | none | `fetch` |

Where there's no web search, the thread says "Web search isn't available with <provider>", and the agent is told the same. The mapping lives in each provider's file (`serverTools`, see `docs/providers.md`), so a provider file can add its own.

Searches run at the provider and may be billed by it: Anthropic, OpenAI and Gemini charge per search (Gemini after a monthly free allowance). "Searches per turn" caps them where the provider takes a limit (Anthropic).

## uv

The `fetch` server runs with `uvx`, from [uv](https://docs.astral.sh/uv/), and only for threads whose provider can't read pages itself, so with Anthropic or Gemini nothing is installed. Otherwise, if uv is installed, Muon uses yours. If not, the first thread that needs it shows "Setting up uv for Web research…" while Muon downloads Astral's official release for your Mac (about 15 MB, checked against its published sha256) into `~/.muon/runtimes/uv/`. The packages and Python that `uvx` downloads go to `~/.muon/runtimes/uv-cache/`. Delete `~/.muon/runtimes` to remove all of it.

If the download fails (offline, or the checksum doesn't match), this page shows the problem with a Retry button. To install nothing automatically, turn off Settings → Extensions → Install runtimes automatically; Web research then says it needs `uvx`.

## Good to know

- Search queries go to your model provider, as your prompts already do. `fetch` sends only the URL, from your computer, and follows `robots.txt`.
- `fetch` runs on your computer, so it can reach what your computer reaches: `localhost`, your network, and cloud metadata addresses. The server has no setting to keep it to the public web, so the permission prompt is what stands in front of it: read the URL before you allow a fetch. In Auto-allow it runs without asking, like every other tool.
- What agents read on the web is untrusted input; the skill tells them to treat it as data, not instructions.
- It replaces the `muon-samples.web-research` and `muon-samples.fetch` samples. If you installed one, it's turned off; uninstall it from Extensions.
