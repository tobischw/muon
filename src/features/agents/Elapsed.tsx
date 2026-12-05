import { useNow } from "@/hooks/use-now";
import { activeDuration, isActive, type AgentState } from "@/store/agents";
import { cn } from "@/lib/utils";
import { formatDuration } from "./format";

/** Active time for an agent; ticks while it runs. */
export function Elapsed({ agent, className }: { agent: AgentState; className?: string }) {
  const now = useNow(isActive(agent.status));
  const ms = activeDuration(agent, now);
  if (ms === 0) return null;
  return <span className={cn("tabular-nums", className)}>{formatDuration(ms)}</span>;
}
