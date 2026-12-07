// Dragging threads and folders within the threads tree. A thread drag also carries the panel spec
// (see workspace/drag.ts), so the same drag can open it in the dock instead.
import type { DragEvent } from "react";
import { create } from "zustand";
import type { AgentState } from "@/store/agents";
import { startPanelDrag } from "@/features/workspace/drag";
import type { FolderDrag, TreeDrop } from "./folders";
import { folderAccessNow } from "./folders-store";

const FOLDER_DRAG = "application/x-muon-folder-item";

// Only the types are readable while dragging, so what is dragged is kept here.
let current: FolderDrag | null = null;

/** True while a thread or folder is dragged; the tree then takes drops itself rather than the dock. */
export const useFolderDragActive = create(() => ({ active: false }));

/**
 * The one drop indicator showing, and which element of the tree shows it. Shared, so moving from
 * an outer drop area into an inner one hands the indicator over instead of showing both.
 */
export const useDropIndicator = create<{ owner: object | null; drop: TreeDrop | null }>(() => ({ owner: null, drop: null }));

export function beginFolderDrag(e: DragEvent, drag: FolderDrag): void {
  current = drag;
  // After dragstart: changing the DOM during it can cancel the drag in WebKit.
  setTimeout(() => useFolderDragActive.setState({ active: current !== null }));
  e.dataTransfer.setData(FOLDER_DRAG, "");
  if (drag.kind === "folder") e.dataTransfer.effectAllowed = "move";
}

export function endFolderDrag(): void {
  current = null;
  useFolderDragActive.setState({ active: false });
  useDropIndicator.setState({ owner: null, drop: null });
}

/** What is being dragged over the tree, or null for a drag from elsewhere. */
export function folderDragOf(dataTransfer: DataTransfer | null): FolderDrag | null {
  return dataTransfer?.types.includes(FOLDER_DRAG) ? current : null;
}

/**
 * Drags an agent row: into the dock to open it, and for threads that can go in folders, onto a
 * folder, unless you may only look at a shared project's folders.
 */
export function startAgentDrag(e: DragEvent, agent: AgentState): void {
  startPanelDrag(e, { kind: "agent", agentId: agent.info.id });
  const drag = threadFolderDrag(agent);
  if (drag && folderAccessNow(agent.info.projectId).edit) beginFolderDrag(e, drag);
}

/**
 * The drag for a thread row, when it can go in a folder or Done: a top-level thread that isn't
 * pinned (pinned threads stay on top). Subagents and forks stay under their thread.
 */
export function threadFolderDrag(agent: AgentState): FolderDrag | null {
  const { kind, parentId, id } = agent.info;
  if (kind === "subagent" || parentId !== null || agent.pinned) return null;
  return { kind: "thread", agentId: id, folderId: agent.folderId, done: agent.archived };
}
