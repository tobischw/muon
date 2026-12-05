import { Clock } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { SCHEDULE_SHORTCUT } from "./picker";

/** Next to send in the new-thread composer: start it later, after other threads or at a time. */
export function ScheduleButton({ onClick, disabled }: { onClick: () => void; disabled?: boolean }) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          size="icon"
          variant="ghost"
          aria-label="Schedule…"
          onClick={onClick}
          disabled={disabled}
          className="size-8 rounded-lg text-muted-foreground"
        >
          <Clock className="size-4" />
        </Button>
      </TooltipTrigger>
      <TooltipContent>
        Schedule… <span className="opacity-60">{SCHEDULE_SHORTCUT}</span>
      </TooltipContent>
    </Tooltip>
  );
}
