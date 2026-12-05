import { useShallow } from "zustand/react/shallow";
import { useAgents } from "@/store/agents-store";
import { AgentRow } from "@/features/agents/AgentRow";
import { SECTION_HEADER } from "@/features/agents/section";
import { useActiveProject } from "@/features/workspace/tabs-store";
import { ReminderRow } from "./ReminderRow";
import { pendingReminders, selectReminderThreads, selectScheduledThreads } from "./schedule";

/**
 * Scheduled threads that haven't started, then reminders that haven't gone off, near the top of
 * the sidebar; blocked ones first in each.
 */
export function ScheduledThreads() {
  const projectId = useActiveProject();
  const scheduled = useAgents(useShallow((s) => selectScheduledThreads(s, projectId)));
  const reminding = useAgents(useShallow((s) => selectReminderThreads(s, projectId)));
  const reminders = pendingReminders(reminding);
  const count = scheduled.length + reminders.length;
  if (count === 0) return null;

  return (
    <section className="mx-2 mb-2 flex flex-col gap-1 border-b pb-2">
      <h2 className={SECTION_HEADER}>
        Scheduled
        <span className="tabular-nums">{count}</span>
      </h2>
      {scheduled.map((agent) => (
        <AgentRow key={agent.info.id} agent={agent} depth={0} />
      ))}
      {reminders.map(({ threadId, reminder }) => (
        <ReminderRow key={reminder.id} threadId={threadId} reminder={reminder} />
      ))}
    </section>
  );
}
