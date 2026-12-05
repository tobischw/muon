import { cn } from "@/lib/utils";
import type { Step } from "./steps";

/** Recent steps, older ones fading, so the latest work reads first. */
export function StepList({ steps, className }: { steps: Step[]; className?: string }) {
  if (steps.length === 0) return null;
  return (
    <ul className={cn("flex flex-col gap-0.5 text-xs", className)}>
      {steps.map((step, i) => (
        <li
          key={step.key}
          className="flex min-w-0 gap-1.5"
          style={{ opacity: 0.45 + (0.55 * (i + 1)) / steps.length }}
        >
          <span className="truncate text-foreground/80">{step.title}</span>
          <span className={cn("shrink-0 tabular-nums", step.ok ? "text-muted-foreground" : "text-status-failed")}>{step.summary}</span>
        </li>
      ))}
    </ul>
  );
}
