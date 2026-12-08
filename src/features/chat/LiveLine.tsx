import type { AgentState } from "@/store/agents";
import { cn } from "@/lib/utils";
import { ActivityElapsed } from "@/features/agents/Elapsed";
import { StatusGlyph } from "@/features/agents/StatusGlyph";
import { activityLine } from "@/features/agents/activity";
import { isRunning } from "@/features/agents/status";

/** What the agent is doing right now, at the end of its transcript. Fades in as a turn starts. */
export function LiveLine({ agent }: { agent: AgentState }) {
  const running = isRunning(agent.status);
  return (
    <div className="flex animate-fade-in items-center gap-2.5 text-sm text-muted-foreground">
      {/* In a 16px box, centered on the same line as the tool icons above it. */}
      <StatusGlyph status={agent.status} className="size-4" />
      <span className={cn("min-w-0 truncate", running ? "shimmer-text" : "text-foreground/80")}>{activityLine(agent)}</span>
      <span aria-hidden>·</span>
      <ActivityElapsed agent={agent} />
      <span className="ml-auto shrink-0 text-xs">
        <kbd className="font-mono">Esc</kbd> to stop
      </span>
    </div>
  );
}
