import { ChevronRight } from "lucide-react";
import { COLUMN } from "@/features/chat/column";
import { ExtensionTaskListActions } from "@/features/extensions/contributions/TaskListActions";
import { cn } from "@/lib/utils";
import { isActive, type AgentState } from "@/store/agents";
import { useTaskDock } from "./dock-store";
import { TaskGlyph } from "./TaskGlyph";
import { TaskList } from "./TaskList";
import { TaskProgress } from "./TaskProgress";
import { headlineTask } from "./tasks";

/**
 * The agent's task list, docked above its composer: the one place tasks are shown and edited.
 * Closed, it's one line: progress and where the plan stands. Nothing shows until the agent makes a plan.
 */
export function TaskDock({ agent }: { agent: AgentState }) {
  const open = useTaskDock((s) => s.open);
  const setOpen = useTaskDock((s) => s.setOpen);
  if (agent.tasks.length === 0) return null;
  const current = headlineTask(agent.tasks);

  return (
    <section aria-label="Tasks" className={cn(COLUMN, "pt-2")}>
      <div className="rounded-xl border">
        <div className="flex h-9 min-w-0 items-center">
          <button
            type="button"
            aria-expanded={open}
            onClick={() => setOpen(!open)}
            className="flex h-full min-w-0 flex-1 items-center gap-2.5 px-4 text-left text-sm"
          >
            <ChevronRight className={cn("size-3.5 shrink-0 text-muted-foreground transition-transform", open && "rotate-90")} />
            {open ? (
              <span className="text-muted-foreground">Tasks</span>
            ) : current ? (
              <>
                <TaskGlyph status={current.status} live={isActive(agent.status)} />
                <span className={cn("min-w-0 truncate", current.status === "in_progress" && "font-medium")}>{current.title}</span>
              </>
            ) : (
              <span className="text-muted-foreground">All done</span>
            )}
            <TaskProgress tasks={agent.tasks} className="ml-auto shrink-0 text-xs text-muted-foreground" />
          </button>
          {/* Buttons extensions contribute (taskListActions), e.g. the ticket board. */}
          <ExtensionTaskListActions agentId={agent.info.id} />
        </div>
        {open && <TaskList agent={agent} className="max-h-[40vh] overflow-y-auto px-1 pb-1" />}
      </div>
    </section>
  );
}
