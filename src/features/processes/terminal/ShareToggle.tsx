import { useId } from "react";
import { Switch } from "radix-ui";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import type { ProcessInfo } from "@/lib/protocol";
import { shareTerminal } from "../actions";

/** In a terminal's header: whether the thread's agent may read it and, asking each time, type into it. Off by default. */
export function ShareToggle({ terminal }: { terminal: ProcessInfo }) {
  const id = useId();
  const shared = !!terminal.shared;
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <span className="flex shrink-0 items-center gap-1.5">
          <label htmlFor={id} className="text-xs text-muted-foreground select-none">
            Share with agent
          </label>
          <Switch.Root
            id={id}
            checked={shared}
            onCheckedChange={(on) => shareTerminal(terminal.id, on)}
            className="inline-flex h-4 w-7 shrink-0 items-center rounded-full bg-input transition-colors outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50 data-[state=checked]:bg-primary"
          >
            <Switch.Thumb className="pointer-events-none block size-3 rounded-full bg-background shadow-sm transition-transform data-[state=checked]:translate-x-[14px] data-[state=unchecked]:translate-x-0.5" />
          </Switch.Root>
        </span>
      </TooltipTrigger>
      <TooltipContent>
        {shared ? "The agent can read this terminal, and type into it when you approve" : "Let the agent read this terminal"}
      </TooltipContent>
    </Tooltip>
  );
}
