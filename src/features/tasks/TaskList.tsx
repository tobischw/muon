import { Plus } from "lucide-react";
import { useRef, useState, type DragEvent, type KeyboardEvent } from "react";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import type { TaskId, TaskStatus } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { isActive, type AgentState } from "@/store/agents";
import type { TrackedTask } from "@/store/tasks";
import { openAgent } from "@/features/workspace/open";
import { editTasks } from "./actions";
import { TaskGlyph } from "./TaskGlyph";
import { taskMenu } from "./task-menu";
import { moveOp, nextStatus, TASK_STATUS_LABEL, type DropEdge } from "./tasks";

/** Marks a drag as a task being reordered, so other drop targets ignore it. */
const TASK_DRAG = "application/x-muon-task";

const TITLE_TONE: Record<TaskStatus, string> = {
  pending: "text-foreground/90",
  in_progress: "font-medium text-foreground",
  done: "text-muted-foreground line-through decoration-muted-foreground/50",
  blocked: "text-foreground/90",
  cancelled: "text-muted-foreground/60",
};

interface Drop {
  id: TaskId;
  edge: DropEdge;
}

/**
 * An agent's tasks, editable: click a glyph to step its status, double-click a title to rename,
 * drag to reorder, right-click for more. Clicking a task scrolls the transcript to where it last changed.
 */
export function TaskList({ agent, className }: { agent: AgentState; className?: string }) {
  const agentId = agent.info.id;
  const live = isActive(agent.status);
  const [dragging, setDragging] = useState<TaskId | null>(null);
  const [drop, setDrop] = useState<Drop | null>(null);
  const ids = agent.tasks.map((t) => t.id);

  const endDrag = () => {
    setDragging(null);
    setDrop(null);
  };
  const dragOver = (task: TrackedTask) => (e: DragEvent<HTMLElement>) => {
    if (dragging === null || !e.dataTransfer.types.includes(TASK_DRAG)) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = "move";
    const box = e.currentTarget.getBoundingClientRect();
    const edge: DropEdge = e.clientY < box.top + box.height / 2 ? "before" : "after";
    if (drop?.id !== task.id || drop.edge !== edge) setDrop({ id: task.id, edge });
  };
  const dropOn = (e: DragEvent<HTMLElement>) => {
    e.preventDefault();
    const op = dragging !== null && drop ? moveOp(ids, dragging, drop.id, drop.edge) : null;
    if (op) void editTasks(agentId, op);
    endDrag();
  };

  return (
    <div className={className}>
      <ul aria-label="Tasks" onDragLeave={(e) => !e.currentTarget.contains(e.relatedTarget as Node) && setDrop(null)}>
        {agent.tasks.map((task) => (
          <TaskRow
            key={task.id}
            agent={agent}
            task={task}
            live={live}
            drop={drop?.id === task.id ? drop.edge : null}
            onDragStart={() => setDragging(task.id)}
            onDragOver={dragOver(task)}
            onDrop={dropOn}
            onDragEnd={endDrag}
          />
        ))}
      </ul>
      <AddTask agentId={agentId} />
    </div>
  );
}

interface TaskRowProps {
  agent: AgentState;
  task: TrackedTask;
  live: boolean;
  /** Where a dragged task would land relative to this one. */
  drop: DropEdge | null;
  onDragStart: () => void;
  onDragOver: (e: DragEvent<HTMLElement>) => void;
  onDrop: (e: DragEvent<HTMLElement>) => void;
  onDragEnd: () => void;
}

function TaskRow({ agent, task, live, drop, onDragStart, onDragOver, onDrop, onDragEnd }: TaskRowProps) {
  const agentId = agent.info.id;
  const [renaming, setRenaming] = useState(false);
  const next = nextStatus(task.status);

  const rename = (title: string | null) => {
    setRenaming(false);
    if (title) void editTasks(agentId, { op: "update", id: task.id, title });
  };

  return (
    <ContextMenuFor items={() => taskMenu(agent, task)}>
      <li
        draggable={!renaming}
        onDragStart={(e) => {
          e.dataTransfer.setData(TASK_DRAG, String(task.id));
          e.dataTransfer.effectAllowed = "move";
          onDragStart();
        }}
        onDragOver={onDragOver}
        onDrop={onDrop}
        onDragEnd={onDragEnd}
        onClick={() => openAgent(agentId, { itemKey: task.changeKey ?? undefined })}
        className={cn(
          "flex cursor-default items-start gap-2.5 rounded-md px-2 py-1.5 text-sm transition-colors hover:bg-accent/50 data-[state=open]:bg-accent/50",
          drop === "before" && "shadow-[inset_0_2px_0_0_var(--foreground)]",
          drop === "after" && "shadow-[inset_0_-2px_0_0_var(--foreground)]",
        )}
      >
        <button
          type="button"
          aria-label={`${TASK_STATUS_LABEL[task.status]}: mark ${TASK_STATUS_LABEL[next].toLowerCase()}`}
          title={`Mark ${TASK_STATUS_LABEL[next].toLowerCase()}`}
          onClick={(e) => {
            e.stopPropagation();
            void editTasks(agentId, { op: "update", id: task.id, status: next });
          }}
          className="mt-[3px] rounded-sm outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <TaskGlyph status={task.status} live={live} />
        </button>
        <span className="min-w-0 flex-1">
          {renaming ? (
            <TitleEditor initial={task.title} onDone={rename} />
          ) : (
            <span onDoubleClick={() => setRenaming(true)} className={cn("block break-words", TITLE_TONE[task.status])}>
              {task.title}
            </span>
          )}
          {task.note && (
            <span className={cn("mt-0.5 block text-xs", task.status === "blocked" ? "text-status-waiting" : "text-muted-foreground")}>
              {task.note}
            </span>
          )}
        </span>
      </li>
    </ContextMenuFor>
  );
}

/** Renames in place: Enter or leaving saves, Escape cancels. */
function TitleEditor({ initial, onDone }: { initial: string; onDone: (title: string | null) => void }) {
  const [value, setValue] = useState(initial);
  // Escape ends editing, and the blur that follows must not save.
  const finished = useRef(false);
  const finish = (title: string | null) => {
    if (finished.current) return;
    finished.current = true;
    onDone(title);
  };
  const save = () => {
    const title = value.trim();
    finish(title && title !== initial ? title : null);
  };
  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter") save();
    if (e.key === "Escape") finish(null);
  };
  return (
    <input
      autoFocus
      aria-label="Task title"
      value={value}
      onChange={(e) => setValue(e.target.value)}
      onKeyDown={onKeyDown}
      onBlur={save}
      onClick={(e) => e.stopPropagation()}
      className="w-full rounded-sm bg-transparent outline-none ring-1 ring-ring ring-offset-2 ring-offset-background"
    />
  );
}

function AddTask({ agentId }: { agentId: string }) {
  const [title, setTitle] = useState("");
  const add = () => {
    const text = title.trim();
    if (!text) return;
    setTitle("");
    void editTasks(agentId, { op: "add", title: text });
  };
  return (
    <label className="flex items-center gap-2.5 px-2 text-sm text-muted-foreground">
      <Plus className="size-3.5 shrink-0" />
      <input
        value={title}
        onChange={(e) => setTitle(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") add();
          if (e.key === "Escape") e.currentTarget.blur();
        }}
        placeholder="Add a task"
        className="h-8 min-w-0 flex-1 bg-transparent text-foreground outline-none placeholder:text-muted-foreground"
      />
    </label>
  );
}
