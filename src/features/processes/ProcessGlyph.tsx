import { Check, CircleSlash, X } from "lucide-react";
import type { ProcessStatus } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { processState, STATE_LABEL, type ProcessState } from "./processes";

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
