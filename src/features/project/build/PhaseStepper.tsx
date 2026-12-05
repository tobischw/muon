import { Check } from "lucide-react";
import { cn } from "@/lib/utils";

type StepperPhase = "exploring" | "writing" | "saved";

const PHASES: { phase: StepperPhase; label: string }[] = [
  { phase: "exploring", label: "Exploring" },
  { phase: "writing", label: "Writing" },
  { phase: "saved", label: "Saved" },
];

/** Exploring → Writing → Saved: done steps checked, the current one live, the rest hollow. Marks fade as they change. */
export function PhaseStepper({ phase }: { phase: StepperPhase }) {
  const current = PHASES.findIndex((p) => p.phase === phase);
  return (
    <ol className="flex items-center gap-2 text-xs" aria-label="Progress">
      {PHASES.map(({ phase: step, label }, i) => {
        const state = i < current || phase === "saved" ? "done" : i === current ? "current" : "next";
        return (
          <li key={step} className="flex min-w-0 items-center gap-2" aria-current={state === "current" ? "step" : undefined}>
            {i > 0 && <span aria-hidden className={cn("h-px w-4 shrink-0 transition-colors", state === "next" ? "bg-border" : "bg-foreground/30")} />}
            <span key={state} className="flex animate-fade-in">
              <Marker state={state} saved={step === "saved"} />
            </span>
            <span className={cn(state === "next" ? "text-muted-foreground" : "text-foreground", state === "current" && "font-medium")}>
              {label}
            </span>
          </li>
        );
      })}
    </ol>
  );
}

function Marker({ state, saved }: { state: "done" | "current" | "next"; saved: boolean }) {
  if (state === "done") {
    return <Check aria-hidden className={cn("size-3 shrink-0", saved ? "text-status-done" : "text-foreground/70")} strokeWidth={2.5} />;
  }
  if (state === "current") {
    return <span aria-hidden className="size-2 shrink-0 rounded-full bg-status-working animate-pulse-dot" />;
  }
  return <span aria-hidden className="size-2 shrink-0 rounded-full border border-muted-foreground/50" />;
}
