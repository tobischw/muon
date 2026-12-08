import { RecurringDetails } from "./RecurringDetails";
import { RecurringDialog } from "./RecurringDialog";
import { closeRecurringDialog, useRecurringDialog, useRecurringSchedules } from "./recurring-store";

/** The recurring-schedule dialog that's open, if any: new, edit, or a schedule's details. */
export function RecurringDialogs() {
  const open = useRecurringDialog((s) => s.open);
  const schedules = useRecurringSchedules(open?.projectId ?? null);
  if (!open) return null;
  if (open.kind === "new") return <RecurringDialog projectId={open.projectId} onClose={closeRecurringDialog} />;
  const schedule = schedules.find((s) => s.id === open.scheduleId);
  // Deleted meanwhile (here or by someone else in a shared project).
  if (!schedule) return null;
  return open.kind === "edit" ? (
    <RecurringDialog key={schedule.id} projectId={open.projectId} schedule={schedule} onClose={closeRecurringDialog} />
  ) : (
    <RecurringDetails schedule={schedule} onClose={closeRecurringDialog} />
  );
}
