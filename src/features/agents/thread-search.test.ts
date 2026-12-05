import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope, ThreadFolder } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "@/store/agents";
import { buildFolderTree } from "./folders";
import { filterFolderTree, searchThreads } from "./thread-search";

function info(id: string, opts: { title?: string; branch?: string | null; parentId?: string | null } = {}): AgentInfo {
  const parentId = opts.parentId ?? null;
  return {
    id,
    parentId,
    rootId: parentId ?? id,
    projectId: "p1",
    kind: parentId ? "subagent" : "thread",
    title: opts.title ?? id,
    color: 0,
    options: { model: "m", effort: "high", mode: "autoEdit" },
    cwd: "/tmp",
    branch: opts.branch ?? null,
    forkedFrom: null,
    createdAt: 0,
  };
}

function buildAgents(events: [string, AgentEvent][]) {
  const envs: Envelope[] = events.map(([agentId, event], i) => ({ seq: i + 1, agentId, at: i, event }));
  return applyEvents(initialAgentsState, envs).agents;
}

const spawn = (
  id: string,
  opts: { title?: string; branch?: string | null; parentId?: string | null } = {},
): [string, AgentEvent] => [id, { type: "spawned", agent: info(id, opts) }];

describe("searchThreads", () => {
  it("matches across titles, messages, branches, folders, tasks, and subagents", () => {
    const agents = buildAgents([
      spawn("t1", { title: "Mermaid dark theme", branch: "muon/mermaid" }),
      spawn("t2", { title: "Checkout fixes", branch: "muon/checkout-retry" }),
      ["t2", { type: "userMessage", turn: 1, text: "Please fix Stripe webhook timeout" }],
      spawn("t3", { title: "Refactor store" }),
      spawn("s3", { title: "Inspect cache key", parentId: "t3" }),
      spawn("t4", { title: "Docs cleanup" }),
      ["t4", { type: "movedToFolder", folderId: "f1" }],
      [
        "t4",
        {
          type: "tasksChanged",
          tasks: [{ id: 1, title: "Update API guide", detail: "", status: "pending", note: "" }],
          by: "agent",
        },
      ],
    ]);
    const list = [agents.t1, agents.t2, agents.t3, agents.t4];
    const folderPaths = new Map([["f1", "Documentation"]]);

    // Title match produces no snippet.
    const titleHit = searchThreads(list, "mermaid dark", agents, folderPaths);
    expect(titleHit.map((m) => m.thread.info.id)).toEqual(["t1"]);
    expect(titleHit[0].snippet).toBeNull();

    // Message match produces a snippet.
    const msgHit = searchThreads(list, "stripe webhook", agents, folderPaths);
    expect(msgHit.map((m) => m.thread.info.id)).toEqual(["t2"]);
    expect(msgHit[0].snippet).toContain("Stripe webhook");

    // Subagent match finds the parent thread.
    const subHit = searchThreads(list, "cache key", agents, folderPaths);
    expect(subHit.map((m) => m.thread.info.id)).toEqual(["t3"]);
    expect(subHit[0].snippet).toContain("cache key");

    // Folder name and task title both match.
    expect(searchThreads(list, "documentation", agents, folderPaths).map((m) => m.thread.info.id)).toEqual(["t4"]);
    expect(searchThreads(list, "api guide", agents, folderPaths).map((m) => m.thread.info.id)).toEqual(["t4"]);

    // Multi-term match across title + message.
    expect(searchThreads(list, "checkout stripe", agents, folderPaths).map((m) => m.thread.info.id)).toEqual(["t2"]);
  });
});

describe("filterFolderTree", () => {
  it("keeps folders with matching threads or matching folder names and hides empty folders", () => {
    const agents = buildAgents([
      spawn("t1", { title: "Fix tabs" }),
      spawn("t2", { title: "Add tests" }),
      spawn("t3", { title: "Unfiled note" }),
      ["t1", { type: "movedToFolder", folderId: "ui" }],
      ["t2", { type: "movedToFolder", folderId: "qa" }],
    ]);
    const folders: ThreadFolder[] = [
      { id: "ui", name: "UI", parentId: null, order: 0 },
      { id: "qa", name: "Quality", parentId: null, order: 1 },
    ];
    const tree = buildFolderTree(folders, [agents.t1, agents.t2, agents.t3]);

    // Matching a thread hides non-matching folders and unfiled threads.
    const filtered = filterFolderTree(tree, "tabs", new Set(["t1"]));
    expect(filtered.folders.map((f) => f.folder.id)).toEqual(["ui"]);
    expect(filtered.folders[0].threads.map((t) => t.info.id)).toEqual(["t1"]);
    expect(filtered.threads).toEqual([]);

    // Matching a folder name keeps the folder and its threads.
    const byFolder = filterFolderTree(tree, "quality", new Set());
    expect(byFolder.folders.map((f) => f.folder.id)).toEqual(["qa"]);
    expect(byFolder.folders[0].threads.map((t) => t.info.id)).toEqual(["t2"]);
  });
});
