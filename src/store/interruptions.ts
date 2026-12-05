// When a thread cut off by Muon closing offers Resume. Pure, like the reducer it reads.
import type { AgentState } from "./agents";

/**
 * The notice a thread's interrupted turn ended with, where "Resume" goes, while nothing has
 * happened since: null once it runs again or the user writes. Other notices after it don't count.
 */
export function resumableNoticeKey(agent: AgentState): string | null {
  const { kind } = agent.info;
  if ((kind !== "thread" && kind !== "fork") || agent.status !== "interrupted") return null;
  for (let i = agent.transcript.length - 1; i >= 0; i--) {
    const item = agent.transcript[i];
    if (item.kind !== "notice") return null;
    if (item.interrupted) return item.key;
  }
  return null;
}
