import { fadeUp } from "@/lib/motion";
import { cn } from "@/lib/utils";
import { toolIcon } from "@/features/chat/tool-icons";
import type { ContextStep } from "../context-progress";

/** The agent's latest tool calls, older ones fading, the newest easing in. */
export function ExploreSteps({ steps }: { steps: ContextStep[] }) {
  if (steps.length === 0) return null;
  return (
    <ul className="flex flex-col gap-1 text-xs">
      {steps.map((step, i) => {
        const Icon = toolIcon(step.tool);
        return (
          <li
            key={step.key}
            ref={fadeUp}
            className="flex min-w-0 items-center gap-2 transition-opacity"
            style={{ opacity: 0.4 + (0.6 * (i + 1)) / steps.length }}
          >
            <Icon aria-hidden className="size-3 shrink-0 text-muted-foreground" />
            <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-foreground/80" title={step.target}>
              {step.target}
            </span>
            <span className={cn("shrink-0 tabular-nums", step.ok === false ? "text-status-failed" : "text-muted-foreground")}>
              {step.summary ?? "…"}
            </span>
          </li>
        );
      })}
    </ul>
  );
}
