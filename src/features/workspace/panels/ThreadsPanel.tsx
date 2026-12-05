import { FolderPlus, Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { AgentTree } from "@/features/agents/AgentTree";
import { CleanupBanner } from "@/features/agents/CleanupBanner";
import { DeleteThreadDialog } from "@/features/agents/DeleteThreadDialog";
import { NeedsYou } from "@/features/agents/NeedsYou";
import { ScheduledThreads } from "@/features/schedule/ScheduledThreads";
import { PinnedContextRow } from "@/features/agents/PinnedContextRow";
import { AutoGroupMenu, ThreadSearchSortBar, ThreadSearchToggle } from "@/features/agents/ThreadControls";
import { newFolder } from "@/features/agents/folders-store";
import { openNewThread } from "../open";
import { useActiveProject } from "../tabs-store";

export function ThreadsPanel() {
  const projectId = useActiveProject();
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex gap-1 p-2 pb-1.5">
        <Button variant="outline" onClick={openNewThread} className="h-9 min-w-0 flex-1 justify-start gap-2">
          <Plus className="size-4" />
          New thread
          <kbd className="ml-auto font-mono text-[11px] opacity-60">⌘N</kbd>
        </Button>
        {projectId && (
          <>
            <Button
              variant="ghost"
              size="icon"
              aria-label="New folder"
              title="New folder"
              onClick={() => void newFolder(projectId)}
              className="text-muted-foreground"
            >
              <FolderPlus className="size-4" />
            </Button>
            <AutoGroupMenu projectId={projectId} />
          </>
        )}
        <ThreadSearchToggle />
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
