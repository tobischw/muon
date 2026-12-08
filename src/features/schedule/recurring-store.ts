// Recurring schedules per project, as the engine (or a joined project's host) reports them, the
// dialog that's open for one, and the actions that change them. Failures surface as toasts.
import { useEffect } from "react";
import { toast } from "sonner";
import { create } from "zustand";
import { api, onEngineEvent } from "@/lib/api";
import type { AgentId, ProjectId, RecurringRequest, RecurringSchedule } from "@/lib/protocol";

const NONE: RecurringSchedule[] = [];

export const useRecurring = create<{ byProject: Record<ProjectId, RecurringSchedule[]> }>(() => ({ byProject: {} }));

/** Which recurring-schedule dialog is open. Menus, ⌘K and the sidebar open them. */
export type RecurringDialog = { kind: "new"; projectId: ProjectId } | { kind: "edit" | "details"; projectId: ProjectId; scheduleId: string };

export const useRecurringDialog = create<{ open: RecurringDialog | null }>(() => ({ open: null }));

export function openRecurringDialog(dialog: RecurringDialog): void {
  useRecurringDialog.setState({ open: dialog });
}

export function closeRecurringDialog(): void {
  useRecurringDialog.setState({ open: null });
}

function setSchedules(projectId: ProjectId, schedules: RecurringSchedule[]): void {
  useRecurring.setState((s) => ({ byProject: { ...s.byProject, [projectId]: schedules } }));
}

let following: Promise<unknown> | null = null;

/** The project's recurring schedules, fetched on first use and kept current from engine events. */
export function useRecurringSchedules(projectId: ProjectId | null): RecurringSchedule[] {
  const schedules = useRecurring((s) => (projectId ? s.byProject[projectId] : undefined));
  const loaded = schedules !== undefined;
  useEffect(() => {
    following ??= onEngineEvent((event) => {
      if (event.type === "recurringSchedulesChanged") setSchedules(event.projectId, event.schedules);
    });
    if (!projectId || loaded) return;
    api.recurringSchedules(projectId).then(
      (list) => {
        // An event may have arrived meanwhile; it's newer.
        if (!useRecurring.getState().byProject[projectId]) setSchedules(projectId, list);
      },
      (err) => toast.error("Couldn't load recurring schedules", { description: String(err) }),
    );
  }, [projectId, loaded]);
  return schedules ?? NONE;
}

export function useRecurringSchedule(projectId: ProjectId, scheduleId: string): RecurringSchedule | undefined {
  return useRecurringSchedules(projectId).find((s) => s.id === scheduleId);
}

async function attempt<T>(failure: string, run: () => Promise<T>): Promise<T | undefined> {
  try {
    return await run();
  } catch (err) {
    toast.error(failure, { description: String(err) });
    return undefined;
  }
}

/** Throws, so the dialog stays open with the error. */
export function saveRecurring(projectId: ProjectId, scheduleId: string | null, request: RecurringRequest): Promise<RecurringSchedule> {
  return scheduleId ? api.updateRecurringSchedule(projectId, scheduleId, request) : api.createRecurringSchedule(projectId, request);
}

export function setRecurringEnabled(schedule: RecurringSchedule, enabled: boolean): Promise<void | undefined> {
  return attempt(enabled ? "Couldn't turn it on" : "Couldn't turn it off", () =>
    api.setRecurringScheduleEnabled(schedule.projectId, schedule.id, enabled),
  );
}

export function runRecurringNow(schedule: RecurringSchedule): Promise<AgentId | undefined> {
  return attempt("Couldn't start a run", () => api.runRecurringNow(schedule.projectId, schedule.id));
}

export function skipNextRun(schedule: RecurringSchedule): Promise<void | undefined> {
  return attempt("Couldn't skip the next run", () => api.skipNextRecurringRun(schedule.projectId, schedule.id));
}

export function deleteRecurring(schedule: RecurringSchedule): Promise<void | undefined> {
  return attempt("Couldn't delete it", () => api.deleteRecurringSchedule(schedule.projectId, schedule.id));
}
