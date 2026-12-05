import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { contextWarning, readContext } from "@/features/chat/context-meter";
import type { ContextUsage } from "@/lib/protocol";
import { cn } from "@/lib/utils";

/** A tiny dot on a thread row when its context is close to compacting (amber) or to the window's end (red). */
export function ContextDot({ context }: { context: ContextUsage | null }) {
  const warning = context && contextWarning(context);
  if (!context || !warning) return null;
  const full = readContext(context).level === "full";
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <span aria-label={warning} className="grid h-4 place-items-center">
          <span className={cn("size-1.5 rounded-full", full ? "bg-status-failed" : "bg-status-waiting")} />
        </span>
      </TooltipTrigger>
      <TooltipContent>{warning}</TooltipContent>
    </Tooltip>
  );
}
