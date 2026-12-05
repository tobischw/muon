import { GitCompare, ListChecks, Plus } from "lucide-react";
import clsx from "clsx";
import { DockTabs } from "./DockTabs";
import { StatusGlyph, TaskGlyph } from "./Glyphs";
import { TASK_TITLE_TONE } from "./look";
import { taskProgress, type AgentFrame, type Frame } from "./timeline";

/**
 * The right dock group on its Tasks tab (src/features/tasks/ThreadTasks.tsx): the thread's
 * tasks, then those of each subagent that keeps a list.
 */
export function TasksPanel({ thread, frame }: { thread: AgentFrame; frame: Frame }) {
  const groups = [thread, ...thread.childIds.map((id) => frame.byId[id]).filter((a) => a.tasks.length > 0)];
  return (
    <div className="flex h-full min-h-0 flex-col">
      <DockTabs
        tabs={[
          { label: "Changes", lead: <GitCompare className="size-3.5 shrink-0 text-muted-foreground" /> },
          { label: "Tasks", lead: <ListChecks className="size-3.5 shrink-0 text-muted-foreground" />, visible: true },
        ]}
      />
      <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-hidden p-2">
        {groups.map((agent, i) => (
          <TaskGroup key={agent.id} agent={agent} withAdd={i === 0} />
        ))}
      </div>
    </div>
  );
}

function TaskGroup({ agent, withAdd }: { agent: AgentFrame; withAdd: boolean }) {
  return (
    <section>
      <div className="flex h-8 min-w-0 items-center gap-2.5 px-2 text-sm">
        <StatusGlyph status={agent.status} color={agent.color} />
        <span className="min-w-0 truncate font-medium">{agent.title}</span>
        <span className="ml-auto shrink-0 text-xs text-muted-foreground tabular-nums">{taskProgress(agent.tasks)}</span>
      </div>
      <ul>
        {agent.tasks.map((task) => (
          <li key={task.title} className="flex items-start gap-2.5 px-2 py-1.5 text-sm">
            <span className="mt-[3px]">
              <TaskGlyph status={task.status} />
            </span>
            <span className={clsx("min-w-0 flex-1 transition-colors", TASK_TITLE_TONE[task.status])}>{task.title}</span>
          </li>
        ))}
      </ul>
      {withAdd && (
        <div className="flex h-8 items-center gap-2.5 px-2 text-sm text-muted-foreground">
          <Plus className="size-3.5 shrink-0" />
          Add a task
        </div>
      )}
    </section>
  );
}
