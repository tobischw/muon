// Right-click menus for folders in the threads tree, and a thread's "Move to folder" submenu.
import { FolderInput, FolderPlus, Pencil, Trash2 } from "lucide-react";
import type { MenuGroup, MenuItem } from "@/lib/menu";
import type { ProjectId, ThreadFolder } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";
import { threadFolderDrag } from "./folder-drag";
import { folderPaths } from "./folders";
import { deleteFolder, moveThreadToFolder, newFolder, startRenaming, useFolders } from "./folders-store";

export function folderMenu(projectId: ProjectId, folder: ThreadFolder): MenuGroup[] {
  return [
    [
      { label: "Rename", icon: Pencil, onSelect: () => startRenaming(folder.id) },
      { label: "New subfolder", icon: FolderPlus, onSelect: () => void newFolder(projectId, folder.id) },
    ],
    [{ label: "Delete folder", icon: Trash2, destructive: true, onSelect: () => void deleteFolder(projectId, folder.id) }],
  ];
}

/** For threads that can go in folders (see `threadFolderDrag`): every folder, the top level, and a new folder. */
export function moveToFolderItem(agent: AgentState): MenuItem | false {
  if (!threadFolderDrag(agent)) return false;
  const { id, projectId } = agent.info;
  const folders = useFolders.getState().byProject[projectId] ?? [];
  const submenu: MenuItem[] = [
    ...(agent.folderId !== null ? [{ label: "Top level", onSelect: () => void moveThreadToFolder(id, null) }] : []),
    ...folderPaths(folders).map(({ folder, path }) => ({
      label: path,
      disabled: folder.id === agent.folderId,
      onSelect: () => void moveThreadToFolder(id, folder.id),
    })),
    { label: "New folder…", icon: FolderPlus, onSelect: () => void newFolder(projectId, null, id) },
  ];
  return { label: "Move to folder", icon: FolderInput, submenu };
}
