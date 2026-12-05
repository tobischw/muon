// The finished-threads offer's actions: move to Done with Undo, and turn on automatic cleanup.
import { createElement } from "react";
import { toast } from "sonner";
import { settingValue, usePreferences } from "@/features/preferences/store";
import { api } from "@/lib/api";
import type { AgentId, ProjectId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { AutoCleanupNote } from "./AutoCleanupNote";
import { AUTO_ARCHIVE_KEY, AUTO_CLEANUP_HOURS, countThreads, threadsToReopen } from "./cleanup";
import { useCleanup } from "./cleanup-store";
import { DONE_TOAST_MS } from "./done-store";

/**
 * Moves `ids` to Done, out of `offered` finished threads. The rest stay quiet until more finish,
 * so unticked threads aren't offered again right away. `always` also turns on automatic cleanup.
 */
export async function moveFinished(projectId: ProjectId, ids: AgentId[], offered: number, always = false): Promise<void> {
  useCleanup.getState().snooze(projectId, offered - ids.length, Date.now());
  const automatic = always && (await turnOnAutoCleanup());

  const moved = await settle(ids, (id) => api.archiveThread(id, true), "Couldn't move");
  if (moved.length === 0) return;
  toast(`Moved ${countThreads(moved.length)} to Done`, {
    description: automatic ? createElement(AutoCleanupNote, { hours: AUTO_CLEANUP_HOURS }) : undefined,
    duration: DONE_TOAST_MS,
    action: { label: "Undo", onClick: () => void undoMove(projectId, moved, offered) },
  });
}

/** Sets the automatic cleanup to AUTO_CLEANUP_HOURS; false if that didn't save (the store toasts why). */
async function turnOnAutoCleanup(): Promise<boolean> {
  await usePreferences.getState().load();
  await usePreferences.getState().set(AUTO_ARCHIVE_KEY, AUTO_CLEANUP_HOURS);
  return settingValue<number>(AUTO_ARCHIVE_KEY, 0) === AUTO_CLEANUP_HOURS;
}

/** Reopens the moved threads still in Done, and keeps the offer quiet for them. */
async function undoMove(projectId: ProjectId, moved: AgentId[], offered: number): Promise<void> {
  useCleanup.getState().snooze(projectId, offered, Date.now());
  await settle(threadsToReopen(useAgents.getState(), moved), (id) => api.archiveThread(id, false), "Couldn't reopen");
}

/** Runs `step` for every thread; returns the ids it worked for, with one error toast for the rest. */
async function settle(ids: AgentId[], step: (id: AgentId) => Promise<void>, failure: string): Promise<AgentId[]> {
  const results = await Promise.allSettled(ids.map(step));
  const failed = results.flatMap((r) => (r.status === "rejected" ? [r.reason] : []));
  if (failed.length > 0) toast.error(`${failure} ${countThreads(failed.length)}`, { description: String(failed[0]) });
  return ids.filter((_, i) => results[i].status === "fulfilled");
}
