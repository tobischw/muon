import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope, ThreadFolder } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "@/store/agents";
import { buildFolderTree, canDrop, dropZone, folderActivity, folderMove, folderMoveTargets, folderPaths, isWithinFolder, siblingMove } from "./folders";

const folder = (id: string, parentId: string | null = null, order = 0): ThreadFolder => ({ id, name: id, parentId, order });

function info(id: string, parentId: string | null = null): AgentInfo {
  return {
    id,
    parentId,
    rootId: parentId ?? id,
    projectId: "p1",
    kind: parentId ? "subagent" : "thread",
    title: id,
    color: 0,
    options: { model: "m", effort: "high", mode: "autoEdit" },
    cwd: "/tmp",
    branch: null,
    forkedFrom: null,
    createdAt: 0,
  };
}

function agents(...events: [string, AgentEvent][]) {
  const envs: Envelope[] = events.map(([agentId, event], i) => ({ seq: i + 1, agentId, at: i, event }));
  return applyEvents(initialAgentsState, envs).agents;
}

const spawn = (id: string, parentId: string | null = null): [string, AgentEvent] => [id, { type: "spawned", agent: info(id, parentId) }];
const into = (id: string, folderId: string | null): [string, AgentEvent] => [id, { type: "movedToFolder", folderId }];
const status = (id: string, s: "working" | "waiting" | "idle"): [string, AgentEvent] => [id, { type: "status", status: s, activity: null }];

// docs ⊃ api ⊃ v2; notes at the top level, ordered before docs.
const folders = [folder("docs", null, 1), folder("notes", null, 0), folder("api", "docs"), folder("v2", "api")];

describe("buildFolderTree", () => {
  it("nests folders in order and files threads under them, keeping the threads' order", () => {
    const state = agents(spawn("t1"), spawn("t2"), spawn("t3"), into("t1", "api"), into("t3", "api"));
    const tree = buildFolderTree(folders, [state.t3, state.t2, state.t1]);
    expect(tree.folders.map((n) => n.folder.id)).toEqual(["notes", "docs"]);
    const api = tree.folders[1].folders[0];
    expect(api.depth).toBe(1);
    expect(api.threads.map((t) => t.info.id)).toEqual(["t3", "t1"]);
    expect(api.folders[0].folder.id).toBe("v2");
    expect(tree.threads.map((t) => t.info.id)).toEqual(["t2"]);
  });

  it("puts threads of deleted folders and orphaned or looping folders at the top level", () => {
    const state = agents(spawn("t1"), into("t1", "gone"));
    const broken = [folder("a", "b"), folder("b", "a"), folder("c", "gone")];
    const tree = buildFolderTree(broken, [state.t1]);
    expect(tree.folders.map((n) => n.folder.id).sort()).toEqual(["a", "b", "c"]);
    expect(tree.threads.map((t) => t.info.id)).toEqual(["t1"]);
  });
});

describe("folder paths", () => {
  it("lists every folder depth-first with its path", () => {
    expect(folderPaths(folders).map((p) => p.path)).toEqual(["notes", "docs", "docs / api", "docs / api / v2"]);
  });

  it("knows what is inside what", () => {
    expect(isWithinFolder(folders, "docs", "v2")).toBe(true);
    expect(isWithinFolder(folders, "docs", "docs")).toBe(true);
    expect(isWithinFolder(folders, "api", "docs")).toBe(false);
  });
});

describe("drop rules", () => {
  const dragFolder = (folderId: string) => ({ kind: "folder" as const, folderId });

  it("never drops a folder into itself or its own subfolders", () => {
    expect(canDrop(folders, dragFolder("docs"), { kind: "into", folderId: "v2" })).toBe(false);
    expect(canDrop(folders, dragFolder("docs"), { kind: "into", folderId: "docs" })).toBe(false);
    expect(canDrop(folders, dragFolder("docs"), { kind: "before", folderId: "api" })).toBe(false);
    expect(canDrop(folders, dragFolder("v2"), { kind: "into", folderId: "notes" })).toBe(true);
    expect(canDrop(folders, dragFolder("v2"), { kind: "before", folderId: "docs" })).toBe(true);
  });

  it("skips drops that change nothing", () => {
    expect(canDrop(folders, dragFolder("api"), { kind: "into", folderId: "docs" })).toBe(false);
    expect(canDrop(folders, dragFolder("docs"), { kind: "into", folderId: null })).toBe(false);
    expect(canDrop(folders, dragFolder("api"), { kind: "into", folderId: null })).toBe(true);
    const thread = { kind: "thread" as const, agentId: "t1", folderId: "api", done: false };
    expect(canDrop(folders, thread, { kind: "into", folderId: "api" })).toBe(false);
    expect(canDrop(folders, thread, { kind: "into", folderId: null })).toBe(true);
    expect(canDrop(folders, thread, { kind: "before", folderId: "docs" })).toBe(false);
  });

  it("takes threads into Done and back out, but never folders", () => {
    const open = { kind: "thread" as const, agentId: "t1", folderId: "api", done: false };
    const done = { ...open, done: true };
    expect(canDrop(folders, open, { kind: "done" })).toBe(true);
    expect(canDrop(folders, done, { kind: "done" })).toBe(false);
    // Out of Done, even into the folder it was in: it reopens there.
    expect(canDrop(folders, done, { kind: "into", folderId: "api" })).toBe(true);
    expect(canDrop(folders, done, { kind: "into", folderId: null })).toBe(true);
    expect(canDrop(folders, dragFolder("api"), { kind: "done" })).toBe(false);
  });

  it("places folders beside a row near its edges, threads always into it", () => {
    expect(dropZone(dragFolder("a"), "f", 2, 32)).toEqual({ kind: "before", folderId: "f" });
    expect(dropZone(dragFolder("a"), "f", 16, 32)).toEqual({ kind: "into", folderId: "f" });
    expect(dropZone(dragFolder("a"), "f", 30, 32)).toEqual({ kind: "after", folderId: "f" });
    expect(dropZone({ kind: "thread", agentId: "t", folderId: null, done: false }, "f", 2, 32)).toEqual({ kind: "into", folderId: "f" });
  });

  it("turns a drop into a parent and an index among the new siblings", () => {
    const flat = [folder("a", null, 0), folder("b", null, 1), folder("c", null, 2)];
    expect(folderMove(flat, "c", { kind: "before", folderId: "a" })).toEqual({ parentId: null, index: 0 });
    expect(folderMove(flat, "a", { kind: "after", folderId: "b" })).toEqual({ parentId: null, index: 1 });
    expect(folderMove(flat, "a", { kind: "after", folderId: "c" })).toEqual({ parentId: null, index: 2 });
    expect(folderMove(folders, "notes", { kind: "into", folderId: "docs" })).toEqual({ parentId: "docs", index: 1 });
  });
});

describe("folderActivity", () => {
  it("counts threads in the folder and its subfolders, and those running or waiting, subagents included", () => {
    const state = agents(
      spawn("t1"),
      spawn("t2"),
      spawn("t3"),
      spawn("s1", "t2"),
      into("t1", "docs"),
      into("t2", "v2"),
      into("t3", "api"),
      status("s1", "working"),
      status("t3", "waiting"),
    );
    const tree = buildFolderTree(folders, [state.t1, state.t2, state.t3]);
    expect(folderActivity(tree.folders[1], state)).toEqual({ threads: 3, running: 1, waiting: 1 });
    expect(folderActivity(tree.folders[0], state)).toEqual({ threads: 0, running: 0, waiting: 0 });
  });
});

describe("moving folders from the menu", () => {
  const f = (id: string, parentId: string | null, order: number) => ({ id, name: id, parentId, order });
  const folders = [f("a", null, 0), f("b", null, 1), f("c", null, 2), f("a1", "a", 0)];

  it("moves one place among siblings, and stops at the edges", () => {
    expect(siblingMove(folders, "b", -1)).toEqual({ parentId: null, index: 0 });
    expect(siblingMove(folders, "b", 1)).toEqual({ parentId: null, index: 2 });
    expect(siblingMove(folders, "a", -1)).toBeNull();
    expect(siblingMove(folders, "c", 1)).toBeNull();
    expect(siblingMove(folders, "a1", 1)).toBeNull();
  });

  it("offers the top level and other folders, never itself or its own subfolders", () => {
    expect(folderMoveTargets(folders, "a").map((t) => t.parentId)).toEqual(["b", "c"]);
    expect(folderMoveTargets(folders, "a1").map((t) => t.parentId)).toEqual([null, "b", "c"]);
  });
});
