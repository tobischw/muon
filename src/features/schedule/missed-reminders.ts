// Reminders that went off while no window was listening (due while Muon was closed, they fire on
// launch before the UI connects). Each reminder is announced once: live, or at boot from history.
import type { AgentId, MemberId, ProjectId } from "@/lib/protocol";
import type { AgentsState } from "@/store/agents";

const SEEN_KEY = "muon.reminders.seenAt";

/** Older ones aren't news any more, even if never announced (say, after site data was cleared). */
const RECENT_MS = 24 * 60 * 60 * 1000;

export interface FiredReminder {
  threadId: AgentId;
  projectId: ProjectId;
  message: string;
  at: number;
  /** Whose turn set it, in a shared project. */
  setBy?: MemberId;
}

/** Reminders in `state`'s history that went off after `seenAt`, within the last day, oldest first. */
export function unannounced(state: AgentsState, seenAt: number, now: number): FiredReminder[] {
  const since = Math.max(seenAt, now - RECENT_MS);
  return Object.values(state.agents)
    .flatMap((agent) =>
      agent.transcript.flatMap((item) =>
        item.kind === "reminder" && item.at > since
          ? [{ threadId: agent.info.id, projectId: agent.info.projectId, message: item.message, at: item.at, ...(item.setBy && { setBy: item.setBy }) }]
          : [],
      ),
    )
    .sort((a, b) => a.at - b.at);
}

/** When the last announced reminder went off; 0 if none was. */
export function seenAt(): number {
  try {
    return Number(localStorage.getItem(SEEN_KEY)) || 0;
  } catch {
    return 0;
  }
}

/** Remember that reminders up to `at` were announced. */
export function markSeen(at: number): void {
  try {
    if (at > seenAt()) localStorage.setItem(SEEN_KEY, String(at));
  } catch {
    // Without storage a reminder that fires on launch may be announced again next launch.
  }
}
