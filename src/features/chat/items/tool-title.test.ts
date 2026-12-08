import { describe, expect, it } from "vitest";
import type { ToolCall } from "@/lib/protocol";
import { callTitle, commandOf, startsInBackground } from "./tool-title";

const call = (name: string, title: string, extra: Partial<ToolCall> = {}): ToolCall => ({
  id: "c1",
  name,
  title,
  detail: null,
  childAgentId: null,
  ...extra,
});

const bash = (command: string, extra: Partial<ToolCall> = {}) => call("bash", `Run ${command.split("\n")[0].slice(0, 80)}`, { detail: command, ...extra });

describe("callTitle", () => {
  it("prefers the agent's own description", () => {
    expect(callTitle(bash("git status --short; git log --oneline -3", { description: "Check repo status and recent commits" }))).toBe("Check repo status and recent commits");
  });

  it("phrases a command that came without one, from before descriptions too", () => {
    expect(callTitle(bash("git status --short; git log --oneline -3; git remote -v; ls docs"))).toBe("Check git status and more");
    expect(callTitle(bash("pnpm test"))).toBe("Run tests");
    // An old event without the detail still has its command in the title.
    expect(callTitle(call("bash", "Run cargo test"))).toBe("Run tests");
  });

  it("starts background commands rather than running them", () => {
    const server = call("bash", "Start node server.js", { detail: "node server.js" });
    expect(startsInBackground(server)).toBe(true);
    expect(callTitle(server)).toBe("Start server.js");
    expect(callTitle(call("bash", "Start pnpm dev", { detail: "pnpm dev" }))).toBe("Start the dev server");
  });

  it("leaves other tools' titles as the engine wrote them", () => {
    expect(callTitle(call("read_file", "Read src/a.ts"))).toBe("Read src/a.ts");
    expect(callTitle(call("grep", "Search fn view", { detail: "fn view" }))).toBe("Search fn view");
  });
});

describe("commandOf", () => {
  it("is the command line of shell calls only", () => {
    expect(commandOf(bash("ls -la", { description: "List files" }))).toBe("ls -la");
    expect(commandOf(call("bash", "Run ls"))).toBe("ls");
    expect(commandOf(call("read_file", "Read a.ts", { detail: "a.ts" }))).toBeNull();
  });
});
