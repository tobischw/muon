import { ChevronRight, ExternalLink } from "lucide-react";
import clsx from "clsx";
import { formatDuration } from "../../../src/features/agents/format.ts";
import { formatTokens } from "../../../src/lib/format.ts";
import { StatusGlyph } from "./Glyphs";
import type { AgentFrame } from "./timeline";

/**
 * A subagent inline in its parent's transcript (src/features/chat/items/SubagentCard.tsx).
 * Open, it lists its latest steps and what it's doing; folded, only the header shows.
 */
export function SubagentCard({ agent, open }: { agent: AgentFrame; open: boolean }) {
  return (
    <div className="animate-fade-in rounded-lg border">
      <div className="flex h-10 items-center gap-2.5 pr-1.5 pl-3">
        <StatusGlyph status={agent.status} />
        <span className="min-w-0 truncate font-medium">{agent.title}</span>
        <ChevronRight className={clsx("size-3.5 shrink-0 text-muted-foreground", open && "rotate-90")} />
        <span className="ml-auto flex shrink-0 gap-2 text-xs text-muted-foreground tabular-nums">
          {agent.elapsedMs > 0 && <span>{formatDuration(agent.elapsedMs)}</span>}
          <span>{formatTokens(agent.tokens)} tok</span>
        </span>
        <span className="grid size-7 shrink-0 place-items-center text-muted-foreground/70">
          <ExternalLink className="size-3.5" />
        </span>
      </div>
      {open && (
        // Indented to the title, under the glyph's column, with no divider: one quiet surface.
        <div className="flex flex-col gap-1.5 pt-0.5 pr-3 pb-3 pl-9">
          <StepList agent={agent} />
          <span className="block w-fit max-w-full truncate text-sm shimmer-text">{agent.activity}</span>
        </div>
      )}
    </div>
  );
}

/** Recent steps, older ones fading, as in src/features/agents/StepList.tsx. */
function StepList({ agent }: { agent: AgentFrame }) {
  const steps = agent.recentSteps;
  if (steps.length === 0) return null;
  return (
    <ul className="flex flex-col gap-0.5 text-xs">
      {steps.map((step, i) => (
        <li key={i} className="flex min-w-0 gap-1.5" style={{ opacity: 0.45 + (0.55 * (i + 1)) / steps.length }}>
          <span className="truncate text-foreground/80">{step.title}</span>
          <span className="shrink-0 text-muted-foreground tabular-nums">{step.summary}</span>
        </li>
      ))}
    </ul>
  );
}
