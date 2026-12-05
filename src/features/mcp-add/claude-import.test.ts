import { describe, expect, it } from "vitest";
import { claudeCodeCandidates } from "./claude-import";

describe("importing Claude Code's servers", () => {
  it("offers each user-scope server for all projects, sorted, secrets kept out of the definition", () => {
    const servers = {
      github: { type: "stdio", command: "npx", args: ["-y", "@modelcontextprotocol/server-github"], env: { GITHUB_PERSONAL_ACCESS_TOKEN: "ghp_1" } },
      context7: { type: "http", url: "https://mcp.context7.com/mcp" },
      legacy: { type: "sse", url: "https://example.com/sse" },
      broken: "nope",
    };
    const candidates = claudeCodeCandidates(servers);
    expect(candidates.map((c) => [c.name, c.problem])).toEqual([
      ["broken", "It isn’t a server entry"],
      ["context7", null],
      ["github", null],
      ["legacy", "SSE servers aren’t supported; use streamable HTTP"],
    ]);
    expect(candidates[2].add).toEqual({
      name: "github",
      scope: "allProjects",
      server: {
        command: "npx",
        args: ["-y", "@modelcontextprotocol/server-github"],
        env: { GITHUB_PERSONAL_ACCESS_TOKEN: "${secret:GITHUB_PERSONAL_ACCESS_TOKEN}" },
      },
      secrets: { GITHUB_PERSONAL_ACCESS_TOKEN: "ghp_1" },
    });
  });

  it("keeps environment references as they are", () => {
    const [server] = claudeCodeCandidates({ gh: { command: "gh-mcp", env: { GITHUB_TOKEN: "${GITHUB_TOKEN}" } } });
    expect(server.add?.server).toEqual({ command: "gh-mcp", env: { GITHUB_TOKEN: "${GITHUB_TOKEN}" } });
    expect(server.add?.secrets).toEqual({});
  });

  it("offers nothing without servers", () => {
    expect(claudeCodeCandidates(null)).toEqual([]);
    expect(claudeCodeCandidates([])).toEqual([]);
  });
});
