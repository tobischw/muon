// Folders in the threads sidebar: building the tree, ordering, drop rules and what a collapsed folder hides.
import type { AgentId, ThreadFolder } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";

export interface FolderNode {
  folder: ThreadFolder;
  depth: number;
  folders: FolderNode[];
  /** Threads directly in this folder, in the order given. */
  threads: AgentState[];
}

export interface ThreadsTree {
  folders: FolderNode[];
  /** Threads not in any folder. */
  threads: AgentState[];
}

/** Siblings by `order`, then name, so a hand-edited file still sorts the same way every time. */
export function sortFolders(folders: readonly ThreadFolder[]): ThreadFolder[] {
  return [...folders].sort((a, b) => a.order - b.order || a.name.localeCompare(b.name));
}

/**
 * Nests folders and puts each thread in its folder, keeping the threads' order. A thread whose
 * folder is gone, and a folder whose parent is gone or that loops back on itself, show at the top level.
 */
export function buildFolderTree(folders: readonly ThreadFolder[], threads: readonly AgentState[]): ThreadsTree {
  const byId = new Map(folders.map((f) => [f.id, f]));
  const parentOf = (f: ThreadFolder) => (f.parentId !== null && byId.has(f.parentId) && !loops(folders, f) ? f.parentId : null);
  const nodes = new Map<string, FolderNode>();
  const build = (parentId: string | null, depth: number): FolderNode[] =>
    sortFolders(folders.filter((f) => parentOf(f) === parentId)).map((folder) => {
      const node: FolderNode = { folder, depth, folders: [], threads: [] };
      nodes.set(folder.id, node);
      node.folders = build(folder.id, depth + 1);
      return node;
    });
  const tree: ThreadsTree = { folders: build(null, 0), threads: [] };
  for (const thread of threads) {
    const node = thread.folderId === null ? undefined : nodes.get(thread.folderId);
    (node ? node.threads : tree.threads).push(thread);
  }
  return tree;
}

/** Whether following `folder`'s parents ever comes back to it. */
function loops(folders: readonly ThreadFolder[], folder: ThreadFolder): boolean {
  let current = folder.parentId;
  for (let i = 0; current !== null && i <= folders.length; i++) {
    if (current === folder.id) return true;
    current = folders.find((f) => f.id === current)?.parentId ?? null;
  }
  return current !== null;
}

/** True when `id` is `ancestorId` or inside it. */
export function isWithinFolder(folders: readonly ThreadFolder[], ancestorId: string, id: string): boolean {
  let current: string | null = id;
  for (let i = 0; current !== null && i <= folders.length; i++) {
    if (current === ancestorId) return true;
    current = folders.find((f) => f.id === current)?.parentId ?? null;
  }
  return false;
}

/** Every folder depth-first with its path ("Parent / Child"), for pickers. */
export function folderPaths(folders: readonly ThreadFolder[]): { folder: ThreadFolder; path: string }[] {
  const out: { folder: ThreadFolder; path: string }[] = [];
  const visit = (nodes: FolderNode[], prefix: string) => {
    for (const node of nodes) {
      const path = prefix + node.folder.name;
      out.push({ folder: node.folder, path });
      visit(node.folders, `${path} / `);
    }
  };
  visit(buildFolderTree(folders, []).folders, "");
  return out;
}

// ---- Dragging ---------------------------------------------------------------

/** What is being dragged in the threads tree. */
/** A dragged thread remembers its folder, and whether it's in Done. */
export type FolderDrag =
  | { kind: "thread"; agentId: AgentId; folderId: string | null; done: boolean }
  | { kind: "folder"; folderId: string };

/** Where it would land: in a folder (`null`: the top level), or beside a folder among its siblings. */
export type FolderDrop = { kind: "into"; folderId: string | null } | { kind: "before" | "after"; folderId: string };

/** Any drop in the tree: a folder placement, or into Done, which takes threads only. */
export type TreeDrop = FolderDrop | { kind: "done" };

/** The part of a folder row the pointer is over: its top and bottom quarters place a dragged folder beside it. */
export function dropZone(drag: FolderDrag, folderId: string, offsetY: number, height: number): FolderDrop {
  if (drag.kind === "folder") {
    if (offsetY < height / 4) return { kind: "before", folderId };
    if (offsetY > (height * 3) / 4) return { kind: "after", folderId };
  }
  return { kind: "into", folderId };
}

/**
 * Threads go into folders or Done, and a thread taken out of Done may land in its own folder (it
 * reopens there); folders go into or beside folders, never into themselves or their own subfolders.
 */
export function canDrop(folders: readonly ThreadFolder[], drag: FolderDrag, drop: TreeDrop): boolean {
  if (drag.kind === "thread") {
    if (drop.kind === "done") return !drag.done;
    return drop.kind === "into" && (drag.done || drop.folderId !== drag.folderId);
  }
  if (drop.kind === "done") return false;
  const dragged = folders.find((f) => f.id === drag.folderId);
  if (!dragged) return false;
  if (drop.kind === "into") {
    if (drop.folderId === null) return dragged.parentId !== null;
    return drop.folderId !== dragged.parentId && !isWithinFolder(folders, dragged.id, drop.folderId);
  }
  if (drop.folderId === dragged.id) return false;
  const target = folders.find((f) => f.id === drop.folderId);
  return target !== undefined && (target.parentId === null || !isWithinFolder(folders, dragged.id, target.parentId));
}

/** The engine's `moveFolder` arguments for dropping folder `id`: its new parent and index among its new siblings. */
export function folderMove(
  folders: readonly ThreadFolder[],
  id: string,
  drop: FolderDrop,
): { parentId: string | null; index: number } {
  if (drop.kind === "into") {
    const count = folders.filter((f) => f.parentId === drop.folderId && f.id !== id).length;
    return { parentId: drop.folderId, index: count };
  }
  const target = folders.find((f) => f.id === drop.folderId);
  const parentId = target?.parentId ?? null;
  const siblings = sortFolders(folders.filter((f) => f.parentId === parentId && f.id !== id));
  const at = siblings.findIndex((f) => f.id === drop.folderId);
  return { parentId, index: at < 0 ? siblings.length : at + (drop.kind === "after" ? 1 : 0) };
}

/** Moving folder `id` one place up (-1) or down (+1) among its siblings; null at the edge. */
export function siblingMove(
  folders: readonly ThreadFolder[],
  id: string,
  delta: -1 | 1,
): { parentId: string | null; index: number } | null {
  const folder = folders.find((f) => f.id === id);
  if (!folder) return null;
  const siblings = sortFolders(folders.filter((f) => f.parentId === folder.parentId));
  const at = siblings.findIndex((f) => f.id === id);
  const to = at + delta;
  if (at < 0 || to < 0 || to >= siblings.length) return null;
  return { parentId: folder.parentId, index: to };
}

/** Where folder `id` can move: the top level and every folder outside it, except where it already is. */
export function folderMoveTargets(folders: readonly ThreadFolder[], id: string): { parentId: string | null; path: string }[] {
  const folder = folders.find((f) => f.id === id);
  if (!folder) return [];
  const inside = folderPaths(folders)
    .filter(({ folder: f }) => !isWithinFolder(folders, id, f.id) && f.id !== folder.parentId)
    .map(({ folder: f, path }) => ({ parentId: f.id as string | null, path }));
  return folder.parentId === null ? inside : [{ parentId: null, path: "Top level" }, ...inside];
}

// ---- What a collapsed folder hides -------------------------------------------

export interface FolderActivity {
  /** Threads in it and its subfolders. */
  threads: number;
  /** Of those, threads with an agent thinking or working (the thread or one of its subagents). */
  running: number;
  /** Of those, threads with an agent waiting on the user. */
  waiting: number;
}

export function folderActivity(node: FolderNode, agents: Record<AgentId, AgentState>): FolderActivity {
  const total: FolderActivity = { threads: 0, running: 0, waiting: 0 };
  const visit = (n: FolderNode) => {
    for (const thread of n.threads) {
      total.threads++;
      if (anyInThread(agents, thread.info.id, (a) => a.status === "thinking" || a.status === "working")) total.running++;
      if (anyInThread(agents, thread.info.id, (a) => a.status === "waiting")) total.waiting++;
    }
    n.folders.forEach(visit);
  };
  visit(node);
  return total;
}

/** Whether the agent or any agent below it matches. */
function anyInThread(agents: Record<AgentId, AgentState>, id: AgentId, test: (a: AgentState) => boolean): boolean {
  const agent = agents[id];
  if (!agent) return false;
  return test(agent) || agent.children.some((child) => anyInThread(agents, child, test));
}
