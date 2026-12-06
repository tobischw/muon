import { ChevronRight } from "lucide-react";
import type { ReactNode } from "react";
import clsx from "clsx";
import { formatDuration } from "../../../src/features/agents/format.ts";
import { TaskGlyph } from "./Glyphs";
import { taskProgress, type ProcessFrame, type TaskState } from "./timeline";

/** The thread's running dev server, docked above the composer (src/features/processes/ProcessDock.tsx). */
export function ProcessCard({ process }: { process: ProcessFrame }) {
  return (
    <StackCard
      summary={
        <>
          <span className="grid size-3.5 shrink-0 place-items-center text-status-working">
            <span className="size-2 rounded-full bg-current" />
          </span>
          <span className="min-w-0 truncate font-mono text-[12.5px]">{process.command}</span>
        </>
      }
      meta={
        <>
          <span className="hidden font-mono text-xs text-muted-foreground underline decoration-dotted underline-offset-2 @md/center:inline">
            {process.host}
          </span>
          <span className="text-xs text-muted-foreground tabular-nums">{formatDuration(process.runtimeMs)}</span>
        </>
      }
    />
  );
}

/** The thread's plan, closed to one line: the task it's on and how far along (src/features/tasks/TaskDock.tsx). */
export function TaskCard({ tasks }: { tasks: readonly TaskState[] }) {
  const current = tasks.find((t) => t.status === "in_progress") ?? tasks.find((t) => t.status === "pending");
  return (
    <StackCard
      summary={
        current ? (
          <>
            <TaskGlyph status={current.status} />
            <span key={current.title} className={clsx("min-w-0 animate-fade-in truncate", current.status === "in_progress" && "font-medium")}>
              {current.title}
            </span>
          </>
        ) : (
          <span className="text-muted-foreground">All done</span>
        )
      }
      meta={<span className="text-xs text-muted-foreground tabular-nums">{taskProgress(tasks)}</span>}
    />
  );
}

/** One closed card of the stack (src/features/chat/StackCard.tsx): chevron, summary, meta at the right. */
function StackCard({ summary, meta }: { summary: ReactNode; meta: ReactNode }) {
  return (
    <div className="pt-2">
      <div className="flex h-9 min-w-0 items-center gap-2.5 rounded-xl border px-4 text-sm">
        <ChevronRight className="size-3.5 shrink-0 text-muted-foreground" />
        {summary}
        <span className="ml-auto flex shrink-0 items-center gap-2">{meta}</span>
      </div>
    </div>
  );
}
