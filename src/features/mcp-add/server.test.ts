import { describe, expect, it } from "vitest";
import {
  addProblem,
  describeEffect,
  effectOf,
  entryProblem,
  entrySecrets,
  joinCommandLine,
  looksSecret,
  secretRefs,
  sentValues,
  splitCommandLine,
} from "./server";

describe("MCP server entries", () => {
  it("says what a server runs or connects to", () => {
    expect(describeEffect(effectOf({ command: "uvx", args: ["mcp-server-fetch"] }))).toBe("Runs `uvx mcp-server-fetch` on your computer");
    expect(describeEffect(effectOf({ type: "http", url: "https://mcp.linear.app/mcp" }))).toBe("Connects to mcp.linear.app");
    expect(describeEffect(effectOf({ command: "npx", args: ["-y", "a b"] }))).toBe("Runs `npx -y 'a b'` on your computer");
  });

  it("lists every env var and header with the secrets it names", () => {
    expect(sentValues({ type: "http", url: "https://x.dev", headers: { Authorization: "Bearer ${secret:TOKEN}", "X-Team": "core" } })).toEqual([
      { label: "Header", key: "Authorization", value: "Bearer ${secret:TOKEN}", secrets: ["TOKEN"] },
      { label: "Header", key: "X-Team", value: "core", secrets: [] },
    ]);
    expect(entrySecrets({ command: "x", env: { A: "${secret:A}", B: "${secret:A}-${secret:B}" } })).toEqual(["A", "B"]);
    expect(secretRefs("${env:HOME} ${secret:x.y-z}")).toEqual(["x.y-z"]);
  });

  it("checks the shape the engine accepts", () => {
    expect(entryProblem({ command: "uvx" })).toBeNull();
    expect(entryProblem({ url: "https://x.dev/mcp" })).toBeNull();
    expect(entryProblem({ type: "sse", url: "https://x.dev/sse" })).toContain("SSE");
    expect(entryProblem({ type: "http", url: "ftp://x" })).toContain("URL");
    expect(entryProblem({ args: ["x"] })).toContain("command");
    expect(entryProblem({ type: "ws", url: "https://x" })).toContain("isn’t stdio or http");
    expect(entryProblem({ command: "run", args: ["--token", "${secret:T}"] })).toContain("only go in env or header");
    expect(entryProblem({ type: "http", url: "https://x.dev/${secret:T}" })).toContain("only go in env or header");
  });

  it("needs a valid name and a value for every secret", () => {
    const server = { command: "x", env: { TOKEN: "${secret:TOKEN}" } };
    expect(addProblem({ name: "", server, scope: "project", secrets: { TOKEN: "t" } })).toBe("Name it");
    expect(addProblem({ name: "a b", server, scope: "project", secrets: { TOKEN: "t" } })).toContain("Names use");
    expect(addProblem({ name: "ok", server, scope: "project", secrets: {} })).toBe("Enter TOKEN");
    expect(addProblem({ name: "ok", server, scope: "project", secrets: { TOKEN: "t" } })).toBeNull();
  });

  it("guesses which literal values are credentials", () => {
    expect(looksSecret("GITHUB_TOKEN", "ghp_1")).toBe(true);
    expect(looksSecret("X-Api-Key", "k")).toBe(true);
    expect(looksSecret("Authorization", "Bearer abc")).toBe(true);
    expect(looksSecret("X-Custom", "Basic dXNlcg==")).toBe(true);
    expect(looksSecret("GITHUB_TOKEN", "${GITHUB_TOKEN}")).toBe(false);
    expect(looksSecret("MODE", "dev")).toBe(false);
    expect(looksSecret("TOKEN", "")).toBe(false);
  });

  it("splits command lines like a shell and joins them back", () => {
    expect(splitCommandLine(`npx -y "@scope/server" --dir 'my folder' a\\ b`)).toEqual(["npx", "-y", "@scope/server", "--dir", "my folder", "a b"]);
    expect(splitCommandLine(`run "say \\"hi\\""`)).toEqual(["run", 'say "hi"']);
    expect(splitCommandLine(`run ''`)).toEqual(["run", ""]);
    expect(splitCommandLine(`run "open`)).toEqual({ error: "A quote isn’t closed" });
    const words = ["uvx", "it's", "a b", "plain"];
    expect(splitCommandLine(joinCommandLine(words))).toEqual(words);
  });
});
