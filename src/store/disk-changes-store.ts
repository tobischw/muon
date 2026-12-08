// What changed on disk in the folders views show, and telling the engine which folders those are.
// Views call the hooks below: each keeps its folder watched while it's mounted and returns a
// version that changes with agents' edits and with changes made anywhere else.
import { useEffect } from "react";
import { create } from "zustand";
import { api, onEngineEvent } from "@/lib/api";
import type { AgentId, ProjectId } from "@/lib/protocol";
import { selectWorktreeVersion } from "./agents";
import { useAgents } from "./agents-store";
import {
  NO_DISK_CHANGES,
  NOTHING_SHOWN,
  applyFilesChanged,
  checkoutDiskVersion,
  countView,
  fileDiskVersion,
  watchList,
  worktreeDiskVersion,
  type DiskChanges,
  type FolderKind,
} from "./disk-changes";

export const useDiskChanges = create<DiskChanges>(() => NO_DISK_CHANGES);

let listening = false;

function listen(): void {
  if (listening) return;
  listening = true;
  void onEngineEvent((event) => {
    if (event.type === "filesChanged") useDiskChanges.setState((s) => applyFilesChanged(s, event));
  });
}

let shown = NOTHING_SHOWN;
/** The list the engine last took, as JSON; null when it should be sent again. */
let sent: string | null = null;
let sending: ReturnType<typeof setTimeout> | null = null;

/** A layout change mounts and unmounts many views at once: the engine hears the result once. */
const SETTLE_MS = 50;

function countShown(kind: FolderKind, id: string, change: 1 | -1): void {
  shown = countView(shown, kind, id, change);
  sending ??= setTimeout(sendWatchList, SETTLE_MS);
}

function sendWatchList(): void {
  sending = null;
  const list = watchList(shown);
  const json = JSON.stringify(list);
  if (json === sent) return;
  sent = json;
  api.watchFiles(list.threads, list.projects).catch(() => {
    sent = null;
  });
}

/** Keeps the folder watched while the calling view is mounted. */
function useShown(kind: FolderKind, id: string | null): void {
  useEffect(() => {
    if (!id) return;
    listen();
    countShown(kind, id, 1);
    return () => countShown(kind, id, -1);
  }, [kind, id]);
}

/** Changes anywhere in the thread's worktree, by its agents or on disk: for views of all of it. */
export function useWorktreeVersion(threadId: AgentId | null): number {
  useShown("threads", threadId);
  const byAgents = useAgents((s) => (threadId ? selectWorktreeVersion(s, threadId) : 0));
  const onDisk = useDiskChanges((s) => (threadId ? worktreeDiskVersion(s, threadId) : 0));
  return byAgents + onDisk;
}

/** Changes that may have touched one file of the thread's worktree: for views of just that file. */
export function useFileVersion(threadId: AgentId | null, path: string): number {
  useShown("threads", threadId);
  const byAgents = useAgents((s) => (threadId ? selectWorktreeVersion(s, threadId) : 0));
  const onDisk = useDiskChanges((s) => (threadId ? fileDiskVersion(s, threadId, path) : 0));
  return byAgents + onDisk;
}

/** Changes in the project's own checkout: its files, branch and commits. */
export function useCheckoutVersion(projectId: ProjectId | null): number {
  useShown("projects", projectId);
  return useDiskChanges((s) => (projectId ? checkoutDiskVersion(s, projectId) : 0));
}
