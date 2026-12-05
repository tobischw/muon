import { useRef, useState, type KeyboardEvent } from "react";
import { ChevronRight, Folder, FolderOpen } from "lucide-react";
import { useShallow } from "zustand/react/shallow";
import type { AgentId, ProjectId, ThreadFolder } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { useAgents } from "@/store/agents-store";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import { AgentBranch } from "./AgentBranch";
import { TreeConnector } from "./AgentRow";
import { StatusGlyph } from "./StatusGlyph";
import { beginFolderDrag, endFolderDrag } from "./folder-drag";
import { folderMenu } from "./folder-menu";
import { dropZone, folderActivity, type FolderNode } from "./folders";
import { renameFolder, startRenaming, useCollapsedFolders, useFolders } from "./folders-store";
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
    <div {...contents.handlers} className={cn("flex flex-col gap-px rounded-md", dropInto && "bg-accent/70")}>
      <ContextMenuFor items={() => folderMenu(projectId, folder)}>
        <div
          {...row.handlers}
          className="relative flex items-center rounded-md transition-colors hover:bg-accent/60 data-[state=open]:bg-accent/60"
          style={{ paddingLeft: depth * 18 }}
        >
          {depth > 0 && <TreeConnector depth={depth} />}
          {beside && (
            <span
              aria-hidden
              className={cn("pointer-events-none absolute right-1 h-px bg-foreground", beside === "before" ? "top-0" : "bottom-0")}
              style={{ left: depth * 18 + 8 }}
            />
          )}
          {renaming ? (
            <div className="flex min-w-0 flex-1 items-center gap-2.5 py-1.5 pr-2 pl-2">
              <FolderOpen className="size-3.5 shrink-0 text-muted-foreground" />
              <NameField projectId={projectId} folder={folder} className={depth === 0 ? "text-[15px]" : "text-sm"} />
            </div>
          ) : (
            <button
              type="button"
              aria-expanded={!collapsed}
              onClick={() => toggle(folder.id)}
              onDoubleClick={() => startRenaming(folder.id)}
              draggable
              onDragStart={(e) => beginFolderDrag(e, { kind: "folder", folderId: folder.id })}
              onDragEnd={endFolderDrag}
              className="flex min-w-0 flex-1 items-center gap-2.5 py-1.5 pr-2 pl-2 text-left"
            >
              {collapsed ? (
                <Folder className="size-3.5 shrink-0 text-muted-foreground" />
              ) : (
                <FolderOpen className="size-3.5 shrink-0 text-muted-foreground" />
              )}
              <span className={cn("min-w-0 flex-1 truncate", depth === 0 ? "text-[15px]" : "text-sm")}>{folder.name}</span>
              {/* What a collapsed folder hides: agents at work or waiting inside it. */}
              {collapsed && activity.waiting > 0 && <StatusGlyph status="waiting" />}
              {collapsed && activity.running > 0 && <StatusGlyph status="working" />}
              {activity.threads > 0 && <span className="text-xs text-muted-foreground tabular-nums">{activity.threads}</span>}
              <ChevronRight
                className={cn("size-3.5 shrink-0 text-muted-foreground transition-transform", !collapsed && "rotate-90")}
              />
            </button>
          )}
        </div>
      </ContextMenuFor>
      {!collapsed && (
        <>
          {node.folders.map((child) => (
            <FolderBranch
              key={child.folder.id}
              node={child}
              projectId={projectId}
              folders={folders}
              forceExpanded={forceExpanded}
              matchHints={matchHints}
            />
          ))}
          {node.threads.map((thread) => (
            <AgentBranch
              key={thread.info.id}
              agent={thread}
              depth={0}
              indent={depth + 1}
              matchHint={matchHints?.get(thread.info.id)}
            />
          ))}
        </>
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
