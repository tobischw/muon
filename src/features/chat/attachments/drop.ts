// Dragging into a chat: files from the OS attach; files from Muon's own tree insert a path.
// OS drags carry the "Files" type; tree drags carry a panel spec (see workspace/drag.ts).
import type { PanelSpec } from "@/features/workspace/panels";

/** Marks a chat area that accepts OS files. */
export const FILE_DROP_ATTR = "data-file-drop";

export function hasFiles(dataTransfer: DataTransfer | null): boolean {
  return dataTransfer?.types.includes("Files") ?? false;
}

/** The path a dropped tree item refers to, if it's a file the agent can read. */
export function referencedPath(spec: PanelSpec | null): string | null {
  switch (spec?.kind) {
    case "file":
    case "diff":
    case "artifact":
      return spec.path;
    default:
      return null;
  }
}

/**
 * Files dropped outside a chat would otherwise open in the window, replacing the app.
 * Runs last (on window), so chat drop zones have already taken their drops. Returns the disposer.
 */
export function guardFileDrops(target: Window = window): () => void {
  const onDragOver = (e: DragEvent) => {
    if (!hasFiles(e.dataTransfer) || (e.target instanceof Element && e.target.closest(`[${FILE_DROP_ATTR}]`))) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "none";
  };
  const onDrop = (e: DragEvent) => {
    if (hasFiles(e.dataTransfer)) e.preventDefault();
  };
  target.addEventListener("dragover", onDragOver);
  target.addEventListener("drop", onDrop);
  return () => {
    target.removeEventListener("dragover", onDragOver);
    target.removeEventListener("drop", onDrop);
  };
}
