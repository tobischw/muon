// User actions on task lists; failures surface as toasts.
import { toast } from "sonner";
import { api } from "@/lib/api";
import type { AgentId, Task, TaskOp } from "@/lib/protocol";
import { useDrafts } from "@/features/chat/drafts-store";
import { openAgent } from "@/features/workspace/open";
import { askAboutText, workOnNextText } from "./tasks";

/** Edits an agent's list; it hears about the change at its next step. */
export async function editTasks(agentId: AgentId, ...ops: TaskOp[]): Promise<void> {
  try {
    await api.editTasks(agentId, ops);
  } catch (err) {
    toast.error("Couldn't change the task", { description: String(err) });
  }
}

/** Opens the agent with a question about the task started in its composer. */
export function askAboutTask(agentId: AgentId, task: Task): void {
  useDrafts.getState().restore(agentId, askAboutText(task));
  openAgent(agentId);
}

/** Tells the agent to take this task next: at its next step if it's working, else as a new turn. */
export async function workOnTaskNext(agentId: AgentId, task: Task): Promise<void> {
  try {
    await api.sendMessage(agentId, workOnNextText(task), "steer");
  } catch (err) {
    toast.error("Couldn't send the message", { description: String(err) });
  }
}
