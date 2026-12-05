import { Bell, X } from "lucide-react";
import { cn } from "@/lib/utils";
import { ROW_FOCUS, rowSurface } from "@/features/agents/tree";
import { openAgent } from "@/features/workspace/open";
import { cancelReminder } from "./actions";
import type { PendingReminder } from "./schedule";
import { ScheduleLine } from "./ScheduleLine";

/**
 * A reminder in the Scheduled group: a bell, its message and when it goes off, with Cancel on
 * hover. Clicking it opens the thread that set it.
 */
export function ReminderRow({ threadId, reminder }: PendingReminder) {
  const blocked = reminder.state === "blocked";
  return (
    <div className={cn("group relative flex items-start", rowSurface(false))}>
      <button
        type="button"
        onClick={() => openAgent(threadId)}
        className={cn("flex min-w-0 flex-1 items-start gap-2.5 py-2 pr-2 pl-2 text-left", ROW_FOCUS)}
      >
        <Bell
          aria-label={blocked ? "Reminder, needs you" : "Reminder"}
          className={cn("mt-[3px] size-3.5 shrink-0", blocked ? "text-status-waiting" : "text-muted-foreground")}
          strokeWidth={2.25}
        />
        <span className="min-w-0 flex-1">
          <span className={cn("block truncate text-[15px] leading-5", blocked ? "font-semibold" : "font-medium")}>
            {reminder.message}
          </span>
          <span className={cn("mt-0.5 block truncate text-xs leading-4", blocked ? "text-foreground/80" : "text-muted-foreground")}>
            <ScheduleLine schedule={reminder} />
          </span>
        </span>
      </button>
      <button
        type="button"
        aria-label="Cancel reminder"
        title="Cancel reminder"
        onClick={() => void cancelReminder(threadId, reminder.id)}
        className="mt-2 mr-1 grid size-5 shrink-0 place-items-center rounded-md text-muted-foreground/70 opacity-0 outline-none transition-opacity group-hover:opacity-100 hover:text-foreground focus-visible:opacity-100 focus-visible:ring-2 focus-visible:ring-ring/60"
      >
        <X className="size-3.5" />
      </button>
    </div>
  );
}
