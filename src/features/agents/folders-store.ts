// Sidebar folders per project, as the engine reports them, plus remembered UI state (collapsed folders,
// the folder being renamed) and the actions that change them. Failures surface as toasts. A project
// someone shares with you has its host's folders, which collaborators change through the host.
import { useEffect } from "react";
import { toast } from "sonner";
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import { api, onEngineEvent } from "@/lib/api";
import type { AgentId, ProjectId, ThreadFolder } from "@/lib/protocol";
import { computerOf, roleIn } from "@/features/multiplayer/people";
import { useComputer, useRole } from "@/features/multiplayer/use-people";
import { useRunners } from "@/features/runners/store";
import { useAgents } from "@/store/agents-store";
import { folderAccess, type FolderAccess } from "./folder-access";

const NO_FOLDERS: ThreadFolder[] = [];

interface FoldersStore {
  byProject: Record<ProjectId, ThreadFolder[]>;
  /** The folder whose name is being edited in place. */
  renaming: string | null;
  /** Projects currently running an on-demand auto-group pass. */
  grouping: Record<ProjectId, boolean>;
}

export const useFolders = create<FoldersStore>()(() => ({ byProject: {}, renaming: null, grouping: {} }));

export const useCollapsedFolders = create<{ collapsed: Record<string, true>; toggle: (id: string, open?: boolean) => void }>()(
  persist(
    (set) => ({
      collapsed: {},
      toggle: (id, open) =>
        set((s) => {
          const { [id]: wasCollapsed, ...rest } = s.collapsed;
          const nextOpen = open ?? Boolean(wasCollapsed);
          return { collapsed: nextOpen ? rest : { ...rest, [id]: true } };
        }),
    }),
    { name: "muon.folders", storage: createJSONStorage(() => localStorage) },
  ),
);

function setFolders(projectId: ProjectId, folders: ThreadFolder[]): void {
  useFolders.setState((s) => ({ byProject: { ...s.byProject, [projectId]: folders } }));
}

let following: Promise<unknown> | null = null;

/** The project's folders, fetched on first use and kept current from engine events. */
export function useProjectFolders(projectId: ProjectId | null): ThreadFolder[] {
  const folders = useFolders((s) => (projectId ? s.byProject[projectId] : undefined));
  const loaded = folders !== undefined;
  useEffect(() => {
    following ??= onEngineEvent((event) => {
      if (event.type === "foldersChanged") setFolders(event.projectId, event.folders);
    });
    if (!projectId || loaded) return;
    api.folders(projectId).then(
      (list) => {
        // An event may have arrived meanwhile; it's newer.
        if (!useFolders.getState().byProject[projectId]) setFolders(projectId, list);
      },
      (err) => toast.error("Couldn't load folders", { description: String(err) }),
    );
  }, [projectId, loaded]);
  return folders ?? NO_FOLDERS;
}

export function useFolderAccess(projectId: ProjectId | null): FolderAccess {
  return folderAccess(useComputer(projectId), useRole(projectId));
}

/** `useFolderAccess` for menus and drags, which read the state when they start. */
export function folderAccessNow(projectId: ProjectId): FolderAccess {
  const runners = useRunners.getState().list;
  return folderAccess(computerOf(projectId, runners), roleIn(projectId, runners, useAgents.getState().shared[projectId]));
}

export function startRenaming(folderId: string | null): void {
  useFolders.setState({ renaming: folderId });
}

/** Adds a folder named "New folder" and opens its name for editing; with `agentId`, moves that thread into it. */
export async function newFolder(projectId: ProjectId, parentId: string | null = null, agentId?: AgentId): Promise<void> {
  try {
    const folder = await api.createFolder(projectId, "New folder", parentId);
    const current = useFolders.getState().byProject[projectId] ?? [];
    if (!current.some((f) => f.id === folder.id)) setFolders(projectId, [...current, folder]);
    if (parentId) useCollapsedFolders.getState().toggle(parentId, true);
    if (agentId) await api.moveThreadToFolder(agentId, folder.id);
    startRenaming(folder.id);
  } catch (err) {
    toast.error("Couldn't create the folder", { description: String(err) });
  }
}

export async function renameFolder(projectId: ProjectId, folderId: string, name: string): Promise<void> {
  try {
    await api.renameFolder(projectId, folderId, name);
  } catch (err) {
    toast.error("Couldn't rename the folder", { description: String(err) });
  }
}

/** Its threads and subfolders move up to its parent. */
export async function deleteFolder(projectId: ProjectId, folderId: string): Promise<void> {
  try {
    await api.deleteFolder(projectId, folderId);
    useCollapsedFolders.getState().toggle(folderId, true); // Forget it was collapsed.
  } catch (err) {
    toast.error("Couldn't delete the folder", { description: String(err) });
  }
}

export async function moveFolder(projectId: ProjectId, folderId: string, parentId: string | null, index: number): Promise<void> {
  try {
    await api.moveFolder(projectId, folderId, parentId, index);
  } catch (err) {
    toast.error("Couldn't move the folder", { description: String(err) });
  }
}

/** `null` moves it back to the top level. */
export async function moveThreadToFolder(agentId: AgentId, folderId: string | null): Promise<void> {
  try {
    await api.moveThreadToFolder(agentId, folderId);
  } catch (err) {
    toast.error("Couldn't move the thread", { description: String(err) });
  }
}

/** Runs an on-demand auto-group pass on a project's active unlocked threads. */
export async function autoGroupThreads(projectId: ProjectId): Promise<void> {
  if (useFolders.getState().grouping[projectId]) return;
  useFolders.setState((s) => ({ grouping: { ...s.grouping, [projectId]: true } }));
  try {
    const result = await api.autoGroupThreads(projectId);
    if (result.moved === 0 && result.foldersCreated === 0) {
      toast("Threads are already organized");
    } else if (result.foldersCreated > 0) {
      const threads = result.moved === 1 ? "1 thread" : `${result.moved} threads`;
      const folders = result.foldersCreated === 1 ? "1 new folder" : `${result.foldersCreated} new folders`;
      toast(`Grouped ${threads} (${folders})`);
    } else {
      toast(result.moved === 1 ? "Moved 1 thread" : `Moved ${result.moved} threads`);
    }
  } catch (err) {
    toast.error("Could not group threads", { description: String(err) });
  } finally {
    useFolders.setState((s) => {
      const { [projectId]: _done, ...rest } = s.grouping;
      return { grouping: rest };
    });
  }
}
