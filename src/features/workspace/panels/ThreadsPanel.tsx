import { Plus } from "lucide-react";
import { cn } from "@/lib/utils";
import { AgentTree } from "@/features/agents/AgentTree";
import { CleanupBanner } from "@/features/agents/CleanupBanner";
import { DeleteThreadDialog } from "@/features/agents/DeleteThreadDialog";
import { NeedsYou } from "@/features/agents/NeedsYou";
import { ScheduledThreads } from "@/features/schedule/ScheduledThreads";
import { PinnedContextRow } from "@/features/agents/PinnedContextRow";
import { FoldersMenu, ThreadSearchSortBar, ThreadSearchToggle } from "@/features/agents/ThreadControls";
import { FOLDER_NAME, ROW_FOCUS, rowSurface } from "@/features/agents/tree";
import { openNewThread } from "../open";
import { useActiveProject } from "../tabs-store";

export function ThreadsPanel() {
  const projectId = useActiveProject();
  return (
    <div className="flex h-full min-h-0 flex-col">
      {/* Built like a folder row, so its icon and label line up with the tree's below. */}
      <div className="flex items-center gap-0.5 px-2 pt-2 pb-1">
        <button
          type="button"
          onClick={openNewThread}
          title="New thread (⌘N)"
          className={cn("group flex min-w-0 flex-1 items-center gap-2.5 py-1.5 pr-2 pl-2 text-left", rowSurface(false), ROW_FOCUS)}
        >
          <Plus className="size-3.5 shrink-0" />
          <span className={cn("min-w-0 flex-1 truncate", FOLDER_NAME, "text-foreground")}>New thread</span>
          <kbd className="font-mono text-[11px] text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100">⌘N</kbd>
        </button>
        <ThreadSearchToggle />
        {projectId && <FoldersMenu projectId={projectId} />}
      </div>
      <ThreadSearchSortBar />
      <PinnedContextRow />
      <NeedsYou />
      <ScheduledThreads />
      <CleanupBanner />
      <DeleteThreadDialog />
      <div className="min-h-0 flex-1 overflow-y-auto px-2 pb-3">
        <AgentTree />
      </div>
    </div>
  );
}
