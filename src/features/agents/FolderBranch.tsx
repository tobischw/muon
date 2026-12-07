import { useRef, useState, type KeyboardEvent } from "react";
import { ChevronRight, Folder, FolderOpen } from "lucide-react";
import { useShallow } from "zustand/react/shallow";
import type { AgentId, ProjectId, ThreadFolder } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { useAgents } from "@/store/agents-store";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import { AgentBranch } from "./AgentBranch";
import { StatusGlyph } from "./StatusGlyph";
import { beginFolderDrag, endFolderDrag } from "./folder-drag";
import { folderMenu } from "./folder-menu";
import { dropZone, folderActivity, type FolderNode } from "./folders";
import { renameFolder, startRenaming, useCollapsedFolders, useFolderAccess, useFolders } from "./folders-store";
import { FOLDER_ICON_Y, FOLDER_NAME, ROW_FOCUS, rowSurface, TOP_GLYPH_Y, TREE_INDENT } from "./tree";
import { ParentStem, TreeChild } from "./TreeGuide";
import { useFolderDrop } from "./use-folder-drop";

interface FolderBranchProps {
  node: FolderNode;
  projectId: ProjectId;
  /** All of the project's folders, for the drop rules. */
  folders: readonly ThreadFolder[];
  /** True while searching, so folders holding matches open automatically. */
  forceExpanded?: boolean;
  /** Search match snippets by thread id. */
  matchHints?: ReadonlyMap<AgentId, string | null>;
}


/** A folder row with its subfolders and threads below, collapsible. Threads and folders drop onto it. */
export function FolderBranch({ node, projectId, folders, forceExpanded = false, matchHints }: FolderBranchProps) {
  const { folder, depth } = node;
  const storedCollapsed = useCollapsedFolders((s) => s.collapsed[folder.id] === true);
  const collapsed = !forceExpanded && storedCollapsed;
  const toggle = useCollapsedFolders((s) => s.toggle);
  const renaming = useFolders((s) => s.renaming === folder.id);
  const { edit } = useFolderAccess(projectId);
  const activity = useAgents(useShallow((s) => folderActivity(node, s.agents)));
  // The row itself: into the folder, or for a dragged folder near its edges, beside it.
  const row = useFolderDrop(projectId, folders, (e, drag) => {
    const rect = e.currentTarget.getBoundingClientRect();
    return dropZone(drag, folder.id, e.clientY - rect.top, rect.height);
  });
  // What's listed under it: into the folder.
  const contents = useFolderDrop(projectId, folders, () => ({ kind: "into", folderId: folder.id }));
  const dropInto = row.over?.kind === "into" || contents.over !== null;
  const beside = row.over?.kind === "before" || row.over?.kind === "after" ? row.over.kind : null;

  return (
    <div {...contents.handlers} className={cn("flex flex-col gap-px rounded-lg", dropInto && "bg-foreground/[0.06]")}>
      <ContextMenuFor items={() => folderMenu(projectId, folder)}>
        <div
          {...row.handlers}
          className={cn("group relative flex items-center", rowSurface(false))}
          style={{ paddingLeft: depth * TREE_INDENT }}
        >
          {!collapsed && (node.folders.length > 0 || node.threads.length > 0) && (
            <ParentStem level={depth} glyphY={FOLDER_ICON_Y} gap={1} />
          )}
          {beside && (
            <span
              aria-hidden
              className={cn("pointer-events-none absolute right-1 h-px bg-foreground", beside === "before" ? "top-0" : "bottom-0")}
              style={{ left: depth * TREE_INDENT + 8 }}
            />
          )}
          {renaming ? (
            <div className="flex min-w-0 flex-1 items-center gap-2.5 py-1.5 pr-2 pl-2">
              <FolderOpen className="size-3.5 shrink-0 text-muted-foreground" />
              <NameField projectId={projectId} folder={folder} className={FOLDER_NAME} />
            </div>
          ) : (
            <button
              type="button"
              aria-expanded={!collapsed}
              onClick={() => toggle(folder.id)}
              onDoubleClick={edit ? () => startRenaming(folder.id) : undefined}
              draggable={edit}
              onDragStart={(e) => beginFolderDrag(e, { kind: "folder", folderId: folder.id })}
              onDragEnd={endFolderDrag}
              className={cn("flex min-w-0 flex-1 items-center gap-2.5 py-1.5 pr-2 pl-2 text-left", ROW_FOCUS)}
            >
              {collapsed ? (
                <Folder className="size-3.5 shrink-0 text-muted-foreground" />
              ) : (
                <FolderOpen className="size-3.5 shrink-0 text-muted-foreground" />
              )}
              <span className={cn("min-w-0 flex-1 truncate", FOLDER_NAME)}>{folder.name}</span>
              {/* What a collapsed folder hides: agents at work or waiting inside it. */}
              {collapsed && activity.waiting > 0 && <StatusGlyph status="waiting" />}
              {collapsed && activity.running > 0 && <StatusGlyph status="working" />}
              {/* The folder icon already says open or closed; the chevron is for the pointer. It sits
                  before the count, so counts end where thread rows' times do. */}
              <ChevronRight
                className={cn(
                  "size-3.5 shrink-0 text-muted-foreground/70 opacity-0 transition group-hover:opacity-100",
                  !collapsed && "rotate-90",
                )}
              />
              {activity.threads > 0 && <span className="text-xs text-muted-foreground tabular-nums">{activity.threads}</span>}
            </button>
          )}
        </div>
      </ContextMenuFor>
      {!collapsed && (node.folders.length > 0 || node.threads.length > 0) && (
        <div className="relative flex flex-col gap-1">
          {node.folders.map((child, i) => (
            <TreeChild
              key={child.folder.id}
              level={depth}
              last={i === node.folders.length - 1 && node.threads.length === 0}
              glyphY={TOP_GLYPH_Y}
            >
              <FolderBranch
                node={child}
                projectId={projectId}
                folders={folders}
                forceExpanded={forceExpanded}
                matchHints={matchHints}
              />
            </TreeChild>
          ))}
          {node.threads.map((thread, i) => (
            <TreeChild key={thread.info.id} level={depth} last={i === node.threads.length - 1} glyphY={TOP_GLYPH_Y}>
              <AgentBranch agent={thread} depth={0} indent={depth + 1} matchHint={matchHints?.get(thread.info.id)} />
            </TreeChild>
          ))}
        </div>
      )}
    </div>
  );
}

/** Renames in place: Enter or leaving saves, Escape keeps the old name. */
function NameField({ projectId, folder, className }: { projectId: ProjectId; folder: ThreadFolder; className: string }) {
  const [value, setValue] = useState(folder.name);
  // Escape ends editing, and the blur that follows must not save.
  const finished = useRef(false);
  const finish = (save: boolean) => {
    if (finished.current) return;
    finished.current = true;
    const name = value.trim();
    if (save && name && name !== folder.name) void renameFolder(projectId, folder.id, name);
    startRenaming(null);
  };
  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter") finish(true);
    if (e.key === "Escape") finish(false);
  };
  return (
    <input
      autoFocus
      onFocus={(e) => e.currentTarget.select()}
      aria-label="Folder name"
      value={value}
      onChange={(e) => setValue(e.target.value)}
      onKeyDown={onKeyDown}
      onBlur={() => finish(true)}
      className={cn("min-w-0 flex-1 rounded-sm bg-transparent outline-none ring-1 ring-ring ring-offset-2 ring-offset-background", className)}
    />
  );
}
