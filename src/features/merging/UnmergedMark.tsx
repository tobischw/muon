import { GitMerge } from "lucide-react";
import { cn } from "@/lib/utils";
import type { AgentState } from "@/store/agents";
import { isUnmerged, unmergedLine } from "./merge-state";

/** A quiet mark on a thread row whose branch has commits the project's branch doesn't, once it stopped. */
export function UnmergedMark({ agent, running, className }: { agent: AgentState; running: boolean; className?: string }) {
  if (running || !isUnmerged(agent) || !agent.merge) return null;
  const line = unmergedLine(agent.merge);
  return (
    <span title={line} className={cn("shrink-0 text-muted-foreground", className)}>
      <GitMerge aria-label={line} className="size-3" />
    </span>
  );
}
