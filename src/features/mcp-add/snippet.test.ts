import { describe, expect, it } from "vitest";
import { emptyForm } from "./form";
import { applySnippet, parseSnippet, toCandidate, togglePicked } from "./snippet";

describe("pasted snippets", () => {
  const fetch = { command: "uvx", args: ["mcp-server-fetch"] };

  it("reads a whole .mcp.json", () => {
    const text = JSON.stringify({ mcpServers: { fetch, linear: { type: "http", url: "https://mcp.linear.app/mcp" } } });
    expect(parseSnippet(text)).toEqual({
      entries: [
        { name: "fetch", entry: fetch },
        { name: "linear", entry: { type: "http", url: "https://mcp.linear.app/mcp" } },
      ],
    });
  });

  it("reads a named entry, with or without braces and trailing commas", () => {
    expect(parseSnippet(`{ "fetch": ${JSON.stringify(fetch)} }`)).toEqual({ entries: [{ name: "fetch", entry: fetch }] });
    expect(parseSnippet(`"fetch": { "command": "uvx", "args": ["mcp-server-fetch",], },`)).toEqual({
      entries: [{ name: "fetch", entry: fetch }],
    });
  });

  it("reads a bare entry, which the form names", () => {
    expect(parseSnippet(JSON.stringify(fetch))).toEqual({ entries: [{ name: null, entry: fetch }] });
  });

  it("says what's wrong with the rest", () => {
    expect(parseSnippet("")).toEqual({ entries: [] });
    expect(parseSnippet("uvx mcp-server-fetch")).toEqual({ error: "That isn’t a JSON object" });
    expect(parseSnippet(`{ "fetch": "uvx" }`)).toEqual({ error: "“fetch” isn’t a server entry" });
    expect(parseSnippet(`{ "mcpServers": {} }`)).toEqual({ error: "It has no servers" });
  });

  it("turns entries into servers to add, moving tokens into secrets", () => {
    expect(toCandidate("api", { type: "http", url: "https://api.dev/mcp", headers: { Authorization: "Bearer abc" } }, "project")).toEqual({
      name: "api",
      add: {
        name: "api",
        scope: "project",
        server: { type: "http", url: "https://api.dev/mcp", headers: { Authorization: "${secret:Authorization}" } },
        secrets: { Authorization: "Bearer abc" },
      },
      problem: null,
    });
    expect(toCandidate("old", { type: "sse", url: "https://x.dev/sse" }, "project")).toEqual({
      name: "old",
      add: null,
      problem: "SSE servers aren’t supported; use streamable HTTP",
    });
  });
});

describe("pasting into the form", () => {
  const form = { ...emptyForm("allProjects"), name: "mine" };

  it("fills the form from one server, keeping the scope and, for a bare entry, the name", () => {
    const result = applySnippet(form, `{ "command": "uvx", "args": ["mcp-server-fetch"] }`);
    expect(result && "form" in result && [result.form.name, result.form.commandLine, result.form.scope]).toEqual(["mine", "uvx mcp-server-fetch", "allProjects"]);
    const named = applySnippet(form, `"fetch": { "command": "uvx" }`);
    expect(named && "form" in named && named.form.name).toBe("fetch");
  });

  it("offers several servers to pick from", () => {
    const result = applySnippet(form, JSON.stringify({ mcpServers: { a: { command: "a" }, b: { url: "https://b.dev" } } }));
    expect(result && "entries" in result && result.entries.map((e) => e.name)).toEqual(["a", "b"]);
  });

  it("says why it can't, and does nothing for an empty box", () => {
    expect(applySnippet(form, `{ "type": "sse", "url": "https://x.dev/sse" }`)).toEqual({ error: "SSE servers aren’t supported; use streamable HTTP" });
    expect(applySnippet(form, "  ")).toBeNull();
  });
});

it("toggles picked servers", () => {
  expect([...togglePicked(new Set(["a"]), "b")]).toEqual(["a", "b"]);
  expect([...togglePicked(new Set(["a"]), "a")]).toEqual([]);
});
