import { Check, CircleSlash, RefreshCw, ArrowUpRight, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import type { AgentState } from "@/store/agents";
import { formatDuration } from "@/features/agents/format";
import { openAgent } from "@/features/workspace/open";
import { rebuildContext } from "../actions";
import { count, type ContextProgress } from "../context-progress";
import { BuildCardFrame } from "./BuildCardFrame";
import { PhaseStepper } from "./PhaseStepper";

/** "Context updated · 23 files read · 1m 12s", shown briefly before the card goes away. */
export function SavedCard({ agent, progress }: { agent: AgentState; progress: ContextProgress }) {
  return (
    <BuildCardFrame>
      <p className="flex min-w-0 items-center gap-2 text-sm" role="status">
        <Check aria-hidden className="size-3.5 shrink-0 text-status-done" strokeWidth={2.5} />
        <span className="font-medium">Context updated</span>
        <span className="min-w-0 truncate text-xs text-muted-foreground tabular-nums">
          · {count(progress.filesRead, "file")} read · {formatDuration(agent.activeMs)}
        </span>
      </p>
      <PhaseStepper phase="saved" />
    </BuildCardFrame>
  );
}

interface EndedCardProps {
  agent: AgentState;
  progress: ContextProgress;
  /** Whether you may start it again: only where the project is yours. */
  canRetry: boolean;
  onDismiss: () => void;
}

/** A build that failed or was stopped, calmly, with a way to try again. */
export function EndedCard({ agent, progress, canRetry, onDismiss }: EndedCardProps) {
  const failed = progress.phase === "failed";
  const Icon = failed ? X : CircleSlash;
  return (
    <BuildCardFrame>
      <div className="flex items-start gap-2">
        <Icon aria-hidden className={failed ? "mt-0.5 size-3.5 shrink-0 text-status-failed" : "mt-0.5 size-3.5 shrink-0 text-muted-foreground"} />
        <div className="min-w-0 flex-1">
          <p className="text-sm font-medium">{endedTitle(failed, agent.info.updatesContext === true)}</p>
          {progress.error && (
            <p className="selectable mt-0.5 line-clamp-2 text-xs text-muted-foreground" title={progress.error}>
              {progress.error}
            </p>
          )}
        </div>
        <Button size="icon-xs" variant="ghost" aria-label="Dismiss" onClick={onDismiss} className="-mt-0.5 -mr-1 text-muted-foreground">
          <X />
        </Button>
      </div>
      <div className="-mx-1.5 flex items-center gap-1">
        {canRetry && (
          <Button size="xs" variant="ghost" onClick={() => void rebuildContext(agent.info.projectId)}>
            <RefreshCw />
            Retry
          </Button>
        )}
        <Button size="xs" variant="ghost" onClick={() => openAgent(agent.info.id)}>
          <ArrowUpRight />
          Open agent
        </Button>
      </div>
    </BuildCardFrame>
  );
}

function endedTitle(failed: boolean, update: boolean): string {
  if (failed) return update ? "Couldn't update the project context" : "Couldn't build the project context";
  return update ? "Context update stopped" : "Context build stopped";
}
