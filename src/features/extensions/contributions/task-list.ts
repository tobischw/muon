// Which contributed task-list actions get a button next to an agent's task list. Pure.
import type { CommandContribution, TaskListAction } from "@/lib/protocol";

export interface TaskListButton {
  command: CommandContribution;
  title: string;
  icon: string | null;
}

/** The first action of each extension whose command exists; the task list's header has little room. */
export function taskListButtons(actions: readonly TaskListAction[], commands: readonly CommandContribution[]): TaskListButton[] {
  const byId = new Map(commands.map((c) => [c.id, c]));
  const seen = new Set<string>();
  const buttons: TaskListButton[] = [];
  for (const action of actions) {
    const command = byId.get(action.command);
    if (!command || seen.has(action.extensionId)) continue;
    seen.add(action.extensionId);
    buttons.push({ command, title: action.title, icon: action.icon });
  }
  return buttons;
}
