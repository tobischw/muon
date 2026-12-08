// Marks extensions show on thread rows (`contributes.threadMarks`, set with `muon.ui.setThreadMark`).
// Which ones are on is kept per thread as `<extensionId>/<markId>`; a mark shows only while its
// extension still contributes it, so turning an extension off hides its marks. Pure.
import type { AgentId, ThreadMarkContribution } from "@/lib/protocol";

/** Per thread, the marks that are on, as `<extensionId>/<markId>`. */
export type ThreadMarksOn = Readonly<Record<AgentId, readonly string[]>>;

export const markKey = (extensionId: string, markId: string) => `${extensionId}/${markId}`;

/** `marks` with one mark turned on or off for a thread. A thread with none left is dropped. */
export function setMark(marks: ThreadMarksOn, agentId: AgentId, key: string, on: boolean): ThreadMarksOn {
  const current = marks[agentId] ?? [];
  if (current.includes(key) === on) return marks;
  const next = on ? [...current, key] : current.filter((k) => k !== key);
  const { [agentId]: _old, ...rest } = marks;
  return next.length > 0 ? { ...rest, [agentId]: next } : rest;
}

/** The thread's marks to draw, in the order extensions declare them. */
export function marksFor(marks: ThreadMarksOn, agentId: AgentId, declared: readonly ThreadMarkContribution[]): ThreadMarkContribution[] {
  const on = marks[agentId];
  if (!on || on.length === 0) return [];
  return declared.filter((mark) => on.includes(markKey(mark.extensionId, mark.id)));
}

/** Only the threads that still exist, so marks of deleted threads don't pile up. */
export function keepThreads(marks: ThreadMarksOn, exists: (agentId: AgentId) => boolean): ThreadMarksOn {
  const kept = Object.entries(marks).filter(([agentId]) => exists(agentId));
  return kept.length === Object.keys(marks).length ? marks : Object.fromEntries(kept);
}
