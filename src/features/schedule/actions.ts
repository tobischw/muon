// Scheduled-thread commands, with a toast when one fails.
import { toast } from "sonner";
import { api } from "@/lib/api";
import type { AgentId, AgentOptions, ProjectId, RunnerId, ScheduleEdit } from "@/lib/protocol";
import { editOf, triggerOf, type ScheduleDraft } from "./picker";

async function attempt<T>(failure: string, run: () => Promise<T>): Promise<T | undefined> {
  try {
    return await run();
  } catch (err) {
    toast.error(failure, { description: String(err) });
    return undefined;
  }
}

/**
 * Schedules a new thread from the picker; resolves to its id, or throws so the picker stays open.
 * `target`: the runner it runs on; null for the default.
 */
export function scheduleThread(projectId: ProjectId, draft: ScheduleDraft, options: AgentOptions, target: RunnerId | null = null): Promise<AgentId> {
  const title = draft.title.trim() || null;
  return api.scheduleThread(projectId, { prompt: draft.prompt.trim(), trigger: triggerOf(draft), title, options }, target);
}

export function updateSchedule(threadId: AgentId, draft: ScheduleDraft): Promise<void> {
  return api.updateSchedule(threadId, editOf(draft));
}

export function runNow(threadId: AgentId): Promise<void | undefined> {
  return attempt("Couldn’t start it", () => api.runScheduleNow(threadId));
}

export function cancelSchedule(threadId: AgentId): Promise<void | undefined> {
  return attempt("Couldn’t cancel it", () => api.cancelSchedule(threadId));
}

export function cancelReminder(threadId: AgentId, reminderId: string): Promise<void | undefined> {
  return attempt("Couldn’t cancel the reminder", () => api.cancelReminder(threadId, reminderId));
}

/** Confirms a proposal (with the user's edits, if any) or cancels it with `null`. */
export function resolveProposal(proposalId: string, edit: ScheduleEdit | null): Promise<AgentId | null | undefined> {
  return attempt(edit ? "Couldn’t schedule it" : "Couldn’t cancel it", () => api.resolveScheduleProposal(proposalId, edit));
}
