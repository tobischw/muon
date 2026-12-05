import { useNow } from "@/hooks/use-now";
import type { ProcessInfo } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { formatDuration } from "@/features/agents/format";
import { isRunning, processRuntime } from "./processes";

/** How long a process ran; ticks while it runs. */
export function Runtime({ process, className }: { process: ProcessInfo; className?: string }) {
  const now = useNow(isRunning(process));
  return <span className={cn("shrink-0 tabular-nums", className)}>{formatDuration(processRuntime(process, now))}</span>;
}
