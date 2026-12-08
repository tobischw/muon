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

/** How long the agent has been doing what it's doing now (thinking, a command), for the live line. */
export function ActivityElapsed({ agent, className }: { agent: AgentState; className?: string }) {
  const now = useNow(isActive(agent.status));
  const since = agent.activitySince ?? agent.activeSince;
  if (since === null || !isActive(agent.status)) return null;
  return <span className={cn("tabular-nums", className)}>{formatDuration(Math.max(0, now - since))}</span>;
}
