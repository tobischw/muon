import { StackCard } from "@/features/chat/StackCard";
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
    <StackCard
      label="Tasks"
      open={open}
      onOpenChange={setOpen}
      summary={
        current ? (
          <>
            <TaskGlyph status={current.status} live={isActive(agent.status)} />
            <span className={cn("min-w-0 truncate", current.status === "in_progress" && "font-medium")}>{current.title}</span>
          </>
        ) : (
          <span className="text-muted-foreground">All done</span>
        )
      }
      meta={<TaskProgress tasks={agent.tasks} className="ml-auto shrink-0 text-xs text-muted-foreground" />}
      // Buttons extensions contribute (taskListActions), e.g. the ticket board.
      actions={<ExtensionTaskListActions agentId={agent.info.id} />}
    >
      <TaskList agent={agent} className="max-h-[40vh] overflow-y-auto px-1 pb-1" />
    </StackCard>
  );
}
