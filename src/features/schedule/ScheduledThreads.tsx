import { useShallow } from "zustand/react/shallow";
import { useNow } from "@/hooks/use-now";
import { useAgents } from "@/store/agents-store";
import { AgentRow } from "@/features/agents/AgentRow";
import { SECTION_HEADER } from "@/features/agents/section";
import { useActiveProject } from "@/features/workspace/tabs-store";
import { RecurringRow } from "./RecurringRow";
import { ReminderRow } from "./ReminderRow";
import { sortSchedules } from "./recurring";
import { useRecurringSchedules } from "./recurring-store";
import { pendingReminders, selectReminderThreads, selectScheduledThreads } from "./schedule";

/**
 * Scheduled threads that haven't started, recurring schedules by their next run, then reminders
 * that haven't gone off, near the top of the sidebar; blocked ones first.
 */
export function ScheduledThreads() {
  const projectId = useActiveProject();
  const scheduled = useAgents(useShallow((s) => selectScheduledThreads(s, projectId)));
  const reminding = useAgents(useShallow((s) => selectReminderThreads(s, projectId)));
  const recurring = sortSchedules(useRecurringSchedules(projectId));
  const reminders = pendingReminders(reminding);
  // Next-run labels ("Today 9:00", "Mon 9:00") change at most by the minute.
  const now = useNow(recurring.length > 0, 60_000);
  const count = scheduled.length + recurring.length + reminders.length;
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
      {recurring.map((schedule) => (
        <RecurringRow key={schedule.id} schedule={schedule} now={now} />
      ))}
      {reminders.map(({ threadId, reminder }) => (
        <ReminderRow key={reminder.id} threadId={threadId} reminder={reminder} />
      ))}
    </section>
  );
}
