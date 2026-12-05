// Makes an element of the threads tree take dropped threads and folders.
import { useRef, type DragEvent } from "react";
import { archiveThread } from "@/features/chat/actions";
import type { ProjectId, ThreadFolder } from "@/lib/protocol";
import { endFolderDrag, folderDragOf, useDropIndicator } from "./folder-drag";
import { canDrop, folderMove, type FolderDrag, type TreeDrop } from "./folders";
import { moveFolder, moveThreadToFolder } from "./folders-store";

/**
 * `target` says where a drag over the element would land; `over` is that drop while it's allowed.
 * The innermost element that takes drops wins: a drop it refuses (a thread onto its own folder)
 * does nothing rather than falling through to the element around it.
 */
export function useFolderDrop(
  projectId: ProjectId | null,
  folders: readonly ThreadFolder[],
  target: (e: DragEvent<HTMLElement>, drag: FolderDrag) => TreeDrop,
) {
  const owner = useRef({}).current;
  const over = useDropIndicator((s) => (s.owner === owner ? s.drop : null));

  const show = (drop: TreeDrop | null) => {
    const shown = useDropIndicator.getState();
    if (drop === null) {
      if (shown.owner === owner) useDropIndicator.setState({ owner: null, drop: null });
    } else if (shown.owner !== owner || dropKey(shown.drop) !== dropKey(drop)) {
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

function dropKey(drop: TreeDrop | null): string {
  return drop === null ? "" : drop.kind === "done" ? "done" : `${drop.kind}:${drop.folderId}`;
}

function applyDrop(projectId: ProjectId, folders: readonly ThreadFolder[], drag: FolderDrag, drop: TreeDrop): void {
  if (drag.kind === "thread") {
    if (drop.kind === "done") void archiveThread(drag.agentId, true);
    if (drop.kind === "into") void reopenInto(drag, drop.folderId);
    return;
  }
  if (drop.kind === "done") return;
  const { parentId, index } = folderMove(folders, drag.folderId, drop);
  void moveFolder(projectId, drag.folderId, parentId, index);
}

/** A thread dropped into a folder or the top level: out of Done first if it was there. */
async function reopenInto(drag: Extract<FolderDrag, { kind: "thread" }>, folderId: string | null): Promise<void> {
  if (drag.done) await archiveThread(drag.agentId, false);
  if (folderId !== drag.folderId) await moveThreadToFolder(drag.agentId, folderId);
}
