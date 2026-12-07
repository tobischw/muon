import { useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { Button } from "@/components/ui/button";
import type { ProjectId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { updateAll } from "./actions";
import { mergeSummary, projectThreads, unmergedThreadsLine, updatable } from "./merge-state";
import { useCanMerge } from "./use-merge";

/**
 * A line in a project's Git panel: how many finished threads aren't merged, and bringing every
 * thread that can be up to date with the project's branch. Nothing when there's neither.
 */
export function ThreadsMergeLine({ projectId, onUpdated }: { projectId: ProjectId; onUpdated: () => void }) {
  const summary = useAgents(useShallow((s) => mergeSummary(Object.values(s.agents), projectId)));
  const canMerge = useCanMerge(projectId);
  const [busy, setBusy] = useState(false);
  const offersUpdate = canMerge && summary.updatable > 0;
  if (summary.unmerged === 0 && !offersUpdate) return null;

  const update = async () => {
    setBusy(true);
    const threads = updatable(projectThreads(Object.values(useAgents.getState().agents), projectId));
    await updateAll(threads.map((t) => t.info.id));
    setBusy(false);
    onUpdated();
  };

  return (
    <div className="flex h-9 shrink-0 items-center gap-2 border-b px-3 text-sm text-muted-foreground">
      {summary.unmerged > 0 && <span className="min-w-0 truncate">{unmergedThreadsLine(summary.unmerged, summary.target)}</span>}
      {offersUpdate && (
        <Button size="xs" variant="ghost" className="ml-auto" disabled={busy} onClick={() => void update()}>
          Update all threads
        </Button>
      )}
    </div>
  );
}
