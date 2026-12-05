import { Check } from "lucide-react";
import clsx from "clsx";
import { glyphTint, STATUS_TEXT, TASK_GLYPH_TONE } from "./look";
import type { AgentStatus, TaskStatus } from "./timeline";

/** The app's 14px agent status shape. A new shape fades in, as in the app. */
export function StatusGlyph({ status, color, className }: { status: AgentStatus; color: number; className?: string }) {
  const tint = glyphTint(status, color);
  return (
    <span
      key={status}
      className={clsx("grid size-3.5 shrink-0 animate-fade-in place-items-center", !tint && STATUS_TEXT[status], className)}
      style={tint ? { color: tint } : undefined}
    >
      {status === "working" && <span className="size-2 animate-pulse-dot rounded-full bg-current" />}
      {status === "waiting" && (
        <span className="size-1.5 rounded-full bg-current ring-[1.5px] ring-current ring-offset-[1.5px] ring-offset-background" />
      )}
      {status === "done" && <Check className="size-3.5" strokeWidth={2.5} />}
    </span>
  );
}

/** The app's 14px task status shape. */
export function TaskGlyph({ status }: { status: TaskStatus }) {
  return (
    <span key={status} className={clsx("grid size-3.5 shrink-0 animate-fade-in place-items-center", TASK_GLYPH_TONE[status])}>
      {status === "pending" && <span className="size-2.5 rounded-full border-[1.5px] border-current" />}
      {status === "in_progress" && <span className="size-2 animate-pulse-dot rounded-full bg-current" />}
      {status === "done" && <Check className="size-3.5" strokeWidth={2.5} />}
    </span>
  );
}
