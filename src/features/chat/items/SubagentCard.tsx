import { ChevronRight, ExternalLink } from "lucide-react";
import { useState } from "react";
import { Collapse } from "@/components/Collapse";
import type { AgentId } from "@/lib/protocol";
import { isActive, statusForOutcome } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { activityLine } from "@/features/agents/activity";
import { Elapsed } from "@/features/agents/Elapsed";
import { formatTokens } from "@/lib/format";
import { isRunning } from "@/features/agents/status";
import { StatusGlyph } from "@/features/agents/StatusGlyph";
import { StepList } from "@/features/agents/StepList";
import { recentSteps, reportOf, runEnd, totalTokens } from "@/features/agents/steps";
import { useRoutedModel } from "@/features/providers";
import { openAgent } from "@/features/workspace/open";
import { cn } from "@/lib/utils";

const REPORT_LINES = 4;

interface SubagentCardProps {
  agentId: AgentId;
  fallbackTitle: string;
  /** Which run of the subagent this call started: 1 for the spawn, 2 and up for resumes. */
  run: number;
}

/**
 * A spawned (or resumed) subagent inline in its parent's transcript. Expands in place to follow
 * its latest steps, and shows its report once that run is done; the open button shows its full transcript.
 */
export function SubagentCard({ agentId, fallbackTitle, run }: SubagentCardProps) {
  const agent = useAgents((s) => s.agents[agentId]);
  const [expanded, setExpanded] = useState(true);
  const routed = useRoutedModel(agent?.info ?? null);
  if (!agent) return null;

  // A run that already ended keeps showing how it ended, even once the subagent is resumed.
  const end = runEnd(agent, run);
  const status = end ? statusForOutcome(end.outcome) : agent.status;
  const active = isActive(status);
  const running = isRunning(status);
  const report = end ? end.report : active ? null : reportOf(agent);
  const hasBody = active || Boolean(report);

  return (
    <div className="group rounded-lg border">
      <div className="flex h-10 items-center gap-2.5 pr-1.5 pl-3">
        <button
          type="button"
          aria-expanded={expanded}
          onClick={() => setExpanded(!expanded)}
          className="flex min-w-0 flex-1 items-center gap-2.5 text-left"
        >
          <StatusGlyph status={status} />
          <span className="min-w-0 truncate font-medium">
            {run > 1 && <span className="font-normal text-muted-foreground">Resumed · </span>}
            {agent.info.title || fallbackTitle}
          </span>
          <ChevronRight
            className={cn("size-3.5 shrink-0 text-muted-foreground transition-transform", expanded && "rotate-90")}
          />
        </button>
        {/* Totals are for the whole subagent; the latest run's card carries them. The model it ran
            on is in the tooltip: cards often come in a row, all on the same one. */}
        {!end?.superseded && (
          <span title={routed?.tooltip} className="flex shrink-0 gap-2 text-xs text-muted-foreground tabular-nums">
            <Elapsed agent={agent} />
            <span>{formatTokens(totalTokens(agent))} tok</span>
          </span>
        )}
        <button
          type="button"
          aria-label="Open subagent"
          title="Open"
          onClick={() => openAgent(agentId, { keep: true })}
          className="grid size-7 shrink-0 place-items-center rounded-md text-muted-foreground/70 hover:bg-accent hover:text-foreground"
        >
          <ExternalLink className="size-3.5" />
        </button>
      </div>
      <Collapse open={expanded && hasBody}>
        {/* Indented to the title, under the glyph's column, with no divider: one quiet surface. */}
        <div className="flex flex-col gap-1.5 pt-0.5 pr-3 pb-3 pl-9">
          {active ? (
            <>
              <StepList steps={recentSteps(agent, 3)} />
              <span className={cn("block w-fit max-w-full truncate text-sm", running ? "shimmer-text" : "text-foreground/75")}>
                {activityLine(agent)}
              </span>
            </>
          ) : (
            <p className="selectable line-clamp-4 text-sm whitespace-pre-wrap text-muted-foreground" title={report ?? undefined}>
              {report?.split("\n").slice(0, REPORT_LINES).join("\n")}
            </p>
          )}
        </div>
      </Collapse>
    </div>
  );
}
