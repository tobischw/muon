// Makes an element of the threads tree take dropped threads and folders.
import { useRef, type DragEvent } from "react";
import type { ProjectId, ThreadFolder } from "@/lib/protocol";
import { endFolderDrag, folderDragOf, useDropIndicator } from "./folder-drag";
import { canDrop, folderMove, type FolderDrag, type FolderDrop } from "./folders";
import { moveFolder, moveThreadToFolder } from "./folders-store";

/**
 * `target` says where a drag over the element would land; `over` is that drop while it's allowed.
 * The innermost element that takes drops wins: a drop it refuses (a thread onto its own folder)
 * does nothing rather than falling through to the element around it.
 */
export function useFolderDrop(
  projectId: ProjectId | null,
  folders: readonly ThreadFolder[],
  target: (e: DragEvent<HTMLElement>, drag: FolderDrag) => FolderDrop,
) {
  const owner = useRef({}).current;
  const over = useDropIndicator((s) => (s.owner === owner ? s.drop : null));

  const show = (drop: FolderDrop | null) => {
    const shown = useDropIndicator.getState();
    if (drop === null) {
      if (shown.owner === owner) useDropIndicator.setState({ owner: null, drop: null });
    } else if (shown.owner !== owner || shown.drop?.kind !== drop.kind || shown.drop.folderId !== drop.folderId) {
      useDropIndicator.setState({ owner, drop });
    }
  };

  const onDragOver = (e: DragEvent<HTMLElement>) => {
    const drag = folderDragOf(e.dataTransfer);
    if (!drag || !projectId) return;
    e.stopPropagation();
    const drop = target(e, drag);
    if (!canDrop(folders, drag, drop)) {
      // Nothing lands here, so nothing else should look like it would either.
      useDropIndicator.setState({ owner: null, drop: null });
      return;
    }
    e.preventDefault();
    e.dataTransfer.dropEffect = "move";
    show(drop);
  };
  const onDragLeave = (e: DragEvent<HTMLElement>) => {
    if (!(e.relatedTarget instanceof Node && e.currentTarget.contains(e.relatedTarget))) show(null);
  };
  const onDrop = (e: DragEvent<HTMLElement>) => {
    const drag = folderDragOf(e.dataTransfer);
    if (!drag || !projectId) return;
    e.preventDefault();
    e.stopPropagation();
    const drop = target(e, drag);
    endFolderDrag();
    if (canDrop(folders, drag, drop)) applyDrop(projectId, folders, drag, drop);
  };
  return { over, handlers: { onDragOver, onDragLeave, onDrop } };
}

function applyDrop(projectId: ProjectId, folders: readonly ThreadFolder[], drag: FolderDrag, drop: FolderDrop): void {
  if (drag.kind === "thread") {
    if (drop.kind === "into") void moveThreadToFolder(drag.agentId, drop.folderId);
    return;
  }
  const { parentId, index } = folderMove(folders, drag.folderId, drop);
  void moveFolder(projectId, drag.folderId, parentId, index);
}
