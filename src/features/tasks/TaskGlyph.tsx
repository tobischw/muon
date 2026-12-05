import { Check, Minus } from "lucide-react";
import type { TaskStatus } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { TASK_STATUS_LABEL } from "./tasks";

interface TaskGlyphProps {
  status: TaskStatus;
  /** The agent is running: its task in progress pulses. */
  live?: boolean;
  className?: string;
}

/** A 14px shape per task status, echoing the agent status glyphs, so state reads without color. */
export function TaskGlyph({ status, live, className }: TaskGlyphProps) {
  return (
    <span
      role="img"
      aria-label={TASK_STATUS_LABEL[status]}
      className={cn("grid size-3.5 shrink-0 place-items-center", COLOR[status], className)}
    >
      <Shape status={status} live={live} />
    </span>
  );
}

const COLOR: Record<TaskStatus, string> = {
  pending: "text-muted-foreground",
  in_progress: "text-status-working",
  done: "text-muted-foreground",
  blocked: "text-status-waiting",
  cancelled: "text-muted-foreground/60",
};

function Shape({ status, live }: { status: TaskStatus; live?: boolean }) {
  switch (status) {
    case "pending":
      return <span className="size-2.5 rounded-full border-[1.5px] border-current" />;
    case "in_progress":
      return <span className={cn("size-2 rounded-full bg-current", live && "animate-pulse-dot")} />;
    case "done":
      return <Check className="size-3.5" strokeWidth={2.5} />;
    case "blocked":
      return <span className="size-1.5 rounded-full bg-current ring-[1.5px] ring-current ring-offset-[1.5px] ring-offset-background" />;
    case "cancelled":
      return <Minus className="size-3.5" strokeWidth={2.25} />;
  }
}
