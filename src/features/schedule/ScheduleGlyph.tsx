import { Clock } from "lucide-react";
import { useRef, useState } from "react";
import { Popover, PopoverAnchor, PopoverContent } from "@/components/ui/popover";
import { cn } from "@/lib/utils";
import { useAgents } from "@/store/agents-store";
import type { AgentState } from "@/store/agents";
import { DependencyList } from "./DependencyList";
import { dependencies, formatAt, triggerTime } from "./schedule";

const CLOSE_DELAY_MS = 150;

/**
 * A scheduled thread's clock, in place of its status glyph: amber while blocked. Hovering
 * shows what it waits for, live; each thread there opens on click.
 */
export function ScheduleGlyph({ agent, className }: { agent: AgentState; className?: string }) {
  const [open, setOpen] = useState(false);
  const closing = useRef<ReturnType<typeof setTimeout>>(undefined);
  const agents = useAgents((s) => s.agents);
  const schedule = agent.schedule;
  if (!schedule) return null;

  const show = () => {
    clearTimeout(closing.current);
    setOpen(true);
  };
  const hide = () => {
    closing.current = setTimeout(() => setOpen(false), CLOSE_DELAY_MS);
  };
  const deps = dependencies(agents, schedule.trigger);
  const time = triggerTime(schedule.trigger);
  const blocked = schedule.state === "blocked";

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverAnchor asChild>
        <span
          role="img"
          aria-label={blocked ? "Scheduled, needs you" : "Scheduled"}
          onMouseEnter={show}
          onMouseLeave={hide}
          className={cn(
            "grid size-3.5 shrink-0 place-items-center",
            blocked ? "text-status-waiting" : "text-muted-foreground",
            className,
          )}
        >
          <Clock className="size-3.5" strokeWidth={2.25} />
        </span>
      </PopoverAnchor>
      <PopoverContent
        side="right"
        align="start"
        onOpenAutoFocus={(e) => e.preventDefault()}
        onMouseEnter={show}
        onMouseLeave={hide}
        className="w-64 p-1.5 text-sm"
      >
        {deps.length > 0 && (
          <>
            <div className="px-1.5 pt-0.5 pb-1 text-xs text-muted-foreground">Starts after</div>
            <DependencyList deps={deps} />
          </>
        )}
        {time !== null && (
          <div className="px-1.5 py-1 text-xs text-muted-foreground">At {formatAt(time, Date.now())}</div>
        )}
      </PopoverContent>
    </Popover>
  );
}
