import { Check, CircleSlash, SquareTerminal, X } from "lucide-react";
import type { ProcessInfo, ProcessStatus } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { isRunning, processState, STATE_LABEL, type ProcessState } from "./processes";

const TEXT: Record<ProcessState, string> = {
  running: "text-status-working",
  ok: "text-status-done",
  failed: "text-status-failed",
  killed: "text-status-idle",
};

/** A 14px shape per state, matching the agents' status glyphs: running pulses. */
export function ProcessGlyph({ status, className }: { status: ProcessStatus; className?: string }) {
  const state = processState(status);
  return (
    <span role="img" aria-label={STATE_LABEL[state]} className={cn("grid size-3.5 shrink-0 place-items-center", TEXT[state], className)}>
      {state === "running" && <span className="size-2 rounded-full bg-current animate-pulse-dot" />}
      {state === "ok" && <Check className="size-3.5" strokeWidth={2.5} />}
      {state === "failed" && <X className="size-3.5" strokeWidth={2.5} />}
      {state === "killed" && <CircleSlash className="size-3" strokeWidth={2.25} />}
    </span>
  );
}

/**
 * A process's glyph. The user's open terminal shows as a terminal instead, quiet while its shell
 * waits at the prompt, with a pulsing dot while a command runs in it.
 */
export function ProcessMark({ process, className }: { process: ProcessInfo; className?: string }) {
  if (!process.terminal || !isRunning(process)) return <ProcessGlyph status={process.status} className={className} />;
  const busy = !!process.foreground;
  return (
    <span
      role="img"
      aria-label={busy ? "Your terminal, running a command" : "Your terminal"}
      className={cn("relative grid size-3.5 shrink-0 place-items-center text-muted-foreground", className)}
    >
      <SquareTerminal className="size-3.5" />
      {busy && <span aria-hidden className="absolute -top-0.5 -right-0.5 size-1.5 rounded-full bg-status-working animate-pulse-dot" />}
    </span>
  );
}
