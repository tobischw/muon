import { SquareTerminal } from "lucide-react";
import { useShallow } from "zustand/react/shallow";
import type { AgentId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { useAgents } from "@/store/agents-store";
import { selectRunningProcesses, stillRunningText } from "./processes";

/**
 * On a thread row whose agent has stopped: something it started (a dev server, a watcher) still
 * runs, so the thread isn't quite done. A terminal mark with a pulsing dot; nothing otherwise.
 */
export function StillRunningMark({ threadId, className }: { threadId: AgentId; className?: string }) {
  const running = useAgents(useShallow((s) => selectRunningProcesses(s, threadId)));
  const text = stillRunningText(running);
  if (!text) return null;
  return (
    <span role="img" aria-label={text} title={text} className={cn("relative inline-flex shrink-0 text-muted-foreground", className)}>
      <SquareTerminal className="size-3.5" />
      <span aria-hidden className="absolute -top-0.5 -right-0.5 size-1.5 rounded-full bg-status-working animate-pulse-dot" />
    </span>
  );
}
