import { Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { AgentTree } from "@/features/agents/AgentTree";
import { CleanupBanner } from "@/features/agents/CleanupBanner";
import { DeleteThreadDialog } from "@/features/agents/DeleteThreadDialog";
import { NeedsYou } from "@/features/agents/NeedsYou";
import { ScheduledThreads } from "@/features/schedule/ScheduledThreads";
import { PinnedContextRow } from "@/features/agents/PinnedContextRow";
import { FoldersMenu, ThreadSearchSortBar, ThreadSearchToggle } from "@/features/agents/ThreadControls";
import { openNewThread } from "../open";
import { useActiveProject } from "../tabs-store";

export function ThreadsPanel() {
  const projectId = useActiveProject();
  return (
    <div className="flex h-full min-h-0 flex-col">
      {/* One quiet row: the main action reads like a tree row, then search and folders. */}
      <div className="flex items-center gap-0.5 p-2 pb-1">
        <Button
          variant="ghost"
          onClick={openNewThread}
          className="h-8 min-w-0 flex-1 justify-start gap-2.5 px-2 font-medium"
        >
          <Plus className="size-4" />
          New thread
          <kbd className="ml-auto font-mono text-[11px] font-normal text-muted-foreground">⌘N</kbd>
        </Button>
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
