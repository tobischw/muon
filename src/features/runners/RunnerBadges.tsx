import { Server } from "lucide-react";
import type { RunnerId, RunnerSummary } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { isDown, RUNNER_STATE_DOT, RUNNER_STATE_LABEL, runnerName, runnerTooltip } from "./runners";
import { useRunner } from "./store";

/** A runner's connection state as a small dot in the status colors. */
export function RunnerDot({ runner, className }: { runner: RunnerSummary; className?: string }) {
  const label = RUNNER_STATE_LABEL[runner.state];
  return <span role="img" aria-label={label} title={label} className={cn("size-2 shrink-0 rounded-full", RUNNER_STATE_DOT[runner.state], className)} />;
}

/**
 * A remote thread's mark in the sidebar: a tiny server, red while its runner can't be reached.
 * Nothing for this Mac's threads.
 */
export function RunnerMark({ runnerId, className }: { runnerId: RunnerId | undefined; className?: string }) {
  const runner = useRunner(runnerId);
  if (!runnerId) return null;
  const tooltip = runner ? runnerTooltip(runner) : "Runs on a removed runner";
  return (
    <Server
      role="img"
      aria-label={tooltip}
      className={cn("size-3 shrink-0", runner && isDown(runner) ? "text-status-failed" : "text-muted-foreground", className)}
    >
      <title>{tooltip}</title>
    </Server>
  );
}

/** Where an existing thread runs, in its composer's toolbar: fixed once the thread exists. */
export function RunnerLabel({ runnerId }: { runnerId: RunnerId }) {
  const runner = useRunner(runnerId);
  if (!runner) return null;
  return (
    <span title={runnerTooltip(runner)} className="flex h-8 min-w-0 shrink items-center gap-1.5 px-2 text-sm text-muted-foreground">
      <Server className="size-4 shrink-0" />
      <span className="hidden truncate @md:inline">{runnerName(runner)}</span>
      {runner.state !== "connected" && <RunnerDot runner={runner} />}
    </span>
  );
}
