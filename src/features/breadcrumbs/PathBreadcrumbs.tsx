import { ChevronRight, Folder } from "lucide-react";
import { Fragment, useEffect, useMemo } from "react";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import type { AgentId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { useFileIndex } from "@/store/file-index";
import { useWorktreeVersion } from "@/store/disk-changes-store";
import { artifactLabel } from "@/features/artifacts/kind";
import { fileIcon } from "@/features/inspector/tree/file-icons";
import { openPanel } from "@/features/workspace/open";
import { crumbs, folderEntries, type Crumb } from "./crumbs";

interface PathBreadcrumbsProps {
  /** A worktree path, an `artifact:` path, or a path in the project's history. */
  path: string;
  /** The thread whose worktree holds the file. With it, each segment opens a menu of its folder. */
  threadId?: AgentId | null;
}

/**
 * A file's path as segments, folders quiet and the file name in full. In a worktree, a segment
 * lists the folder it sits in, so the user can move to a sibling file without the file tree.
 */
export function PathBreadcrumbs({ path, threadId = null }: PathBreadcrumbsProps) {
  const list = useMemo(() => crumbs(artifactLabel(path)), [path]);
  return (
    <nav aria-label="File path" title={path} className="flex min-w-0 items-center font-mono text-[13px]">
      {list.map((crumb, i) => {
        const last = i === list.length - 1;
        // Folders give up their width; the file name keeps all of it, up to the width of the bar.
        const className = cn(
          "truncate rounded px-1 py-0.5",
          last ? "max-w-full shrink-0 text-foreground" : "min-w-[3ch] text-muted-foreground",
        );
        return (
          <Fragment key={crumb.path}>
            {i > 0 && <ChevronRight aria-hidden className="size-3 shrink-0 text-muted-foreground/60" />}
            {threadId ? (
              <CrumbMenu threadId={threadId} crumb={crumb} className={className} />
            ) : (
              <span className={className}>{crumb.name}</span>
            )}
          </Fragment>
        );
      })}
    </nav>
  );
}

function CrumbMenu({ threadId, crumb, className }: { threadId: AgentId; crumb: Crumb; className: string }) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        className={cn(className, "cursor-default outline-none hover:bg-accent hover:text-foreground focus-visible:ring-1 focus-visible:ring-ring data-[state=open]:bg-accent data-[state=open]:text-foreground")}
      >
        {crumb.name}
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="max-h-80 min-w-48">
        <FolderItems threadId={threadId} folder={crumb.parent} current={crumb.path} />
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** A folder's entries. Mounted only while its menu is open, so subfolders list on demand. */
function FolderItems({ threadId, folder, current }: { threadId: AgentId; folder: string; current?: string }) {
  const version = useWorktreeVersion(threadId);
  const ensure = useFileIndex((s) => s.ensure);
  const files = useFileIndex((s) => s.byThread[threadId]?.files);
  const failed = useFileIndex((s) => s.errors[threadId] !== undefined);
  useEffect(() => ensure(threadId, version), [threadId, version, ensure]);
  const entries = useMemo(() => folderEntries(files ?? [], folder), [files, folder]);

  if (!files) return <DropdownMenuItem disabled>{failed ? "Could not list files" : "Loading…"}</DropdownMenuItem>;
  if (entries.length === 0) return <DropdownMenuItem disabled>No files</DropdownMenuItem>;
  return entries.map((entry) => {
    const here = entry.path === current;
    if (entry.folder) {
      return (
        <DropdownMenuSub key={entry.path}>
          <DropdownMenuSubTrigger className={cn(here && "bg-accent/60")}>
            <Folder />
            {entry.name}
          </DropdownMenuSubTrigger>
          <DropdownMenuSubContent className="max-h-80 min-w-48 overflow-y-auto">
            <FolderItems threadId={threadId} folder={entry.path} />
          </DropdownMenuSubContent>
        </DropdownMenuSub>
      );
    }
    const Icon = fileIcon(entry.name);
    return (
      <DropdownMenuItem
        key={entry.path}
        className={cn(here && "bg-accent/60")}
        onSelect={() => openPanel({ kind: "file", agentId: threadId, path: entry.path })}
      >
        <Icon />
        {entry.name}
      </DropdownMenuItem>
    );
  });
}
