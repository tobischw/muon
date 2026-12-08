// Right-click menus for folders in the threads tree, and a thread's "Move to folder" submenu.
import { ArrowDown, ArrowUp, FolderInput, FolderPlus, Pencil, Trash2 } from "lucide-react";
import type { MenuGroup, MenuItem } from "@/lib/menu";
import type { ProjectId, ThreadFolder } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";
import { extensionMenuGroup, isSharedProject } from "@/features/extensions/contributions/menu-items";
import { folderTarget } from "@/features/extensions/contributions/menus";
import { threadFolderDrag } from "./folder-drag";
import { folderMoveTargets, folderPaths, siblingMove } from "./folders";
import { deleteFolder, folderAccessNow, moveFolder, moveThreadToFolder, newFolder, startRenaming, useFolders } from "./folders-store";

/** Nothing for someone who may only look at a shared project's folders. */
export function folderMenu(projectId: ProjectId, folder: ThreadFolder): MenuGroup[] {
  if (!folderAccessNow(projectId).edit) return [];
  const folders = useFolders.getState().byProject[projectId] ?? [];
  const up = siblingMove(folders, folder.id, -1);
  const down = siblingMove(folders, folder.id, 1);
  const targets = folderMoveTargets(folders, folder.id);
  return [
    [
      { label: "Rename", icon: Pencil, onSelect: () => startRenaming(folder.id) },
      { label: "New subfolder", icon: FolderPlus, onSelect: () => void newFolder(projectId, folder.id) },
    ],
    [
      { label: "Move up", icon: ArrowUp, disabled: !up, onSelect: () => up && void moveFolder(projectId, folder.id, up.parentId, up.index) },
      { label: "Move down", icon: ArrowDown, disabled: !down, onSelect: () => down && void moveFolder(projectId, folder.id, down.parentId, down.index) },
      targets.length > 0 && {
        label: "Move to",
        icon: FolderInput,
        submenu: targets.map((t) => ({
          label: t.path,
          // Last among its new siblings.
          onSelect: () => void moveFolder(projectId, folder.id, t.parentId, folders.filter((f) => f.parentId === t.parentId).length),
        })),
      },
    ],
    extensionMenuGroup("folder", folderTarget(projectId, folder.id, folder.name, isSharedProject(projectId))),
    [{ label: "Delete folder", icon: Trash2, destructive: true, onSelect: () => void deleteFolder(projectId, folder.id) }],
  ];
}

/** For threads that can go in folders (see `threadFolderDrag`): every folder, the top level, and a new folder. */
export function moveToFolderItem(agent: AgentState): MenuItem | false {
  const { id, projectId } = agent.info;
  if (!threadFolderDrag(agent) || !folderAccessNow(projectId).edit) return false;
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
