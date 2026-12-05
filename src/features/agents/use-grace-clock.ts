import { useEffect, useMemo, useState } from "react";
import type { AgentId } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";
import { nextGraceEnd } from "./thread-live";

/**
 * The time to order live threads by. It only needs to move when a thread's grace period
 * ends (busy threads count as live at any time), so it re-renders then and not on a tick.
 */
export function useGraceClock(threads: readonly AgentState[], agents: Record<AgentId, AgentState>): number {
  const [now, setNow] = useState(Date.now);
  const graceEnd = useMemo(() => nextGraceEnd(threads, agents, now), [threads, agents, now]);
  useEffect(() => {
    if (graceEnd === null) return;
    // At least `graceEnd`, so a timer firing a hair early still moves past it.
    const id = setTimeout(() => setNow(Math.max(Date.now(), graceEnd)), Math.max(0, graceEnd - Date.now()));
    return () => clearTimeout(id);
  }, [graceEnd]);
  return now;
}
