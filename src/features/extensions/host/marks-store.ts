// The thread marks extensions set (`muon.ui.setThreadMark`), kept across launches: a mark like
// "PR open" stays true while Muon is closed, and the extension updates it when it next looks.
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import type { AgentId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { keepThreads, markKey, setMark, type ThreadMarksOn } from "../contributions/thread-marks";

export const useThreadMarks = create<{ marks: ThreadMarksOn }>()(
  persist(() => ({ marks: {} }), { name: "muon.threadMarks", storage: createJSONStorage(() => localStorage) }),
);

/** Sets a mark on a thread the caller found; marks of threads that are gone are dropped meanwhile. */
export function setThreadMark(extensionId: string, markId: string, agentId: AgentId, on: boolean): void {
  const agents = useAgents.getState().agents;
  useThreadMarks.setState((s) => ({ marks: keepThreads(setMark(s.marks, agentId, markKey(extensionId, markId), on), (id) => id in agents) }));
}
