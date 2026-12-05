import { describe, expect, it } from "vitest";
import type { McpServerState, McpServerStatus, ProjectHookFileStatus } from "@/lib/protocol";
import {
  approvalDetails,
  changesServers,
  hookFileDecision,
  hookFileIsPending,
  hookTrigger,
  pendingFirst,
  serverDecision,
  serverIsPending,
  serverStateLabel,
  serverTone,
} from "./tools-and-hooks";

function server(name: string, state: McpServerState, extensionId: string | null = null): McpServerStatus {
  return { name, extensionId, transport: "stdio", target: `npx ${name}`, details: [], state };
}

describe("MCP servers", () => {
  it("lists what an approval covers, Muon's own keys first", () => {
    const details = [
      { text: "Header X-Team: core", warning: false },
      { text: "Header Authorization: Bearer ${ANTHROPIC_API_KEY}: sends the value of $ANTHROPIC_API_KEY (one of Muon's own keys) to example.com", warning: true },
    ];
    const http = { ...server("api", { kind: "needsApproval" }), transport: "http" as const, details };
    expect(approvalDetails(http).map((d) => d.warning)).toEqual([true, false]);
    expect(approvalDetails(server("plain", { kind: "stopped" }))).toEqual([]);
  });

  it("labels each state, counting a running server's tools", () => {
    expect(serverStateLabel({ kind: "running", tools: ["a"] })).toBe("Running · 1 tool");
    expect(serverStateLabel({ kind: "running", tools: ["a", "b"] })).toBe("Running · 2 tools");
    expect(serverStateLabel({ kind: "needsApproval" })).toBe("Needs approval");
    expect(serverTone({ kind: "failed", message: "x", stderr: "" })).toBe("failed");
    expect(serverTone({ kind: "invalid", message: "x" })).toBe("failed");
    expect(serverTone({ kind: "denied" })).toBe("off");
  });

  it("lists servers waiting for approval first, otherwise in the engine's order", () => {
    const list = [server("a", { kind: "stopped" }), server("b", { kind: "needsApproval" }), server("c", { kind: "denied" })];
    expect(pendingFirst(list, serverIsPending).map((s) => s.name)).toEqual(["b", "a", "c"]);
  });

  it("offers decisions for the project's own servers only", () => {
    expect(serverDecision(server("a", { kind: "needsApproval" }))).toBe("pending");
    expect(serverDecision(server("a", { kind: "denied" }))).toBe("denied");
    expect(serverDecision(server("a", { kind: "failed", message: "x", stderr: "" }))).toBe("approved");
    expect(serverDecision(server("a", { kind: "running", tools: [] }, "acme.kit"))).toBeNull();
  });

  it("refetches on the project's own server events and on extension changes", () => {
    expect(changesServers({ type: "mcpServersChanged", projectId: "p1" }, "p1")).toBe(true);
    expect(changesServers({ type: "mcpServersChanged", projectId: "p2" }, "p1")).toBe(false);
    expect(changesServers({ type: "extensionsChanged", generation: 3 }, "p1")).toBe(true);
  });
});

describe("hook files", () => {
  const file = (state: ProjectHookFileStatus["state"]): ProjectHookFileStatus => ({ file: ".muon/hooks.json", hooks: [], state });

  it("maps a file's state to its decision", () => {
    expect(hookFileDecision(file("needsApproval"))).toBe("pending");
    expect(hookFileDecision(file("approved"))).toBe("approved");
    expect(hookFileIsPending(file("denied"))).toBe(false);
  });

  it("names a hook by its event and matcher", () => {
    expect(hookTrigger({ event: "PreToolUse", matcher: "bash" })).toBe("PreToolUse · bash");
    expect(hookTrigger({ event: "Stop", matcher: null })).toBe("Stop");
    expect(hookTrigger({ event: "PostToolUse", matcher: "*" })).toBe("PostToolUse");
  });
});
