// Changes on disk in the folders views show, as the engine reports them (`filesChanged`): versions
// views add to their reload keys, so they follow edits made anywhere, not only agents' tools. And
// which folders views show, which the engine watches.
import type { AgentId, EngineEvent, ProjectId } from "@/lib/protocol";

export type FilesChanged = Extract<EngineEvent, { type: "filesChanged" }>;

/** Paths remembered per thread; past this, they're forgotten and every file counts as changed once. */
const MAX_PATHS = 2000;

/** One thread's worktree. Versions only grow: each is the `count` at which something last changed. */
export interface WorktreeChanges {
  /** Every change heard. */
  count: number;
  /** The last change that didn't say which files, so may have touched any. */
  unlisted: number;
  /** Per path, the last change that named it. */
  named: Readonly<Record<string, number>>;
}

export interface DiskChanges {
  threads: Readonly<Record<AgentId, WorktreeChanges>>;
  /** Per project, changes heard in its checkout. */
  projects: Readonly<Record<ProjectId, number>>;
}

export const NO_DISK_CHANGES: DiskChanges = { threads: {}, projects: {} };

export function applyFilesChanged(state: DiskChanges, event: FilesChanged): DiskChanges {
  if (event.projectId) {
    const count = (state.projects[event.projectId] ?? 0) + 1;
    return { ...state, projects: { ...state.projects, [event.projectId]: count } };
  }
  if (!event.threadId) return state;
  const changes = withChange(state.threads[event.threadId], event.paths);
  return { ...state, threads: { ...state.threads, [event.threadId]: changes } };
}

function withChange(before: WorktreeChanges | undefined, paths: string[] | undefined): WorktreeChanges {
  const count = (before?.count ?? 0) + 1;
  const unlisted = before?.unlisted ?? 0;
  if (!paths) return { count, unlisted: count, named: before?.named ?? {} };
  const named = { ...before?.named };
  for (const path of paths) named[path] = count;
  if (Object.keys(named).length > MAX_PATHS) return { count, unlisted: count, named: {} };
  return { count, unlisted, named };
}

/** Changes anywhere in the thread's worktree: for views of all of it (the file tree, its changes). */
export function worktreeDiskVersion(state: DiskChanges, threadId: AgentId): number {
  return state.threads[threadId]?.count ?? 0;
}

/** Changes that may have touched one file: for views of just that file, which ignore the rest. */
export function fileDiskVersion(state: DiskChanges, threadId: AgentId, path: string): number {
  const changes = state.threads[threadId];
  if (!changes) return 0;
  return Math.max(changes.unlisted, changes.named[path] ?? 0);
}

export function checkoutDiskVersion(state: DiskChanges, projectId: ProjectId): number {
  return state.projects[projectId] ?? 0;
}

/** How many mounted views show each thread's worktree and each project's checkout. */
export interface Shown {
  threads: Readonly<Record<AgentId, number>>;
  projects: Readonly<Record<ProjectId, number>>;
}

export const NOTHING_SHOWN: Shown = { threads: {}, projects: {} };

export type FolderKind = keyof Shown;

/** One more (`+1`) or one fewer (`-1`) view of a folder. */
export function countView(shown: Shown, kind: FolderKind, id: string, change: 1 | -1): Shown {
  const { [id]: views = 0, ...others } = shown[kind];
  const now = views + change;
  return { ...shown, [kind]: now > 0 ? { ...others, [id]: now } : others };
}

/** What the engine is asked to watch: every folder some view shows, in a stable order. */
export function watchList(shown: Shown): { threads: AgentId[]; projects: ProjectId[] } {
  return { threads: Object.keys(shown.threads).sort(), projects: Object.keys(shown.projects).sort() };
}
