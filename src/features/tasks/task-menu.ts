// The right-click menu of a task.
import { ArrowRight, MessageSquare, Trash2 } from "lucide-react";
import type { MenuGroup } from "@/lib/menu";
import type { Task } from "@/lib/protocol";
import { isActive, type AgentState } from "@/store/agents";
import { askAboutTask, editTasks, workOnTaskNext } from "./actions";
import { TASK_STATUS_LABEL, TASK_STATUSES } from "./tasks";

/** Talking about it, its status, and removing it. Renaming is a double-click on the title. */
export function taskMenu(agent: AgentState, task: Task): MenuGroup[] {
  const agentId = agent.info.id;
  // A running subagent takes instructions only from its parent.
  const canMessage = agent.info.kind !== "subagent" || !isActive(agent.status);
  const open = task.status !== "done" && task.status !== "cancelled";
  return [
    [
      canMessage && { label: "Ask about this task", icon: MessageSquare, onSelect: () => askAboutTask(agentId, task) },
      canMessage && open && { label: "Work on this next", icon: ArrowRight, onSelect: () => void workOnTaskNext(agentId, task) },
    ],
    TASK_STATUSES.filter((status) => status !== task.status).map((status) => ({
      label: `Mark ${TASK_STATUS_LABEL[status].toLowerCase()}`,
      onSelect: () => void editTasks(agentId, { op: "update", id: task.id, status }),
    })),
    [{ label: "Remove task", icon: Trash2, destructive: true, onSelect: () => void editTasks(agentId, { op: "remove", id: task.id }) }],
  ];
}
