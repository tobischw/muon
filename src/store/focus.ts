// One-shot requests for a component to take focus or scroll; `n` changes on every request.
import { create } from "zustand";
import type { AgentId } from "@/lib/protocol";

interface FocusRequest<T> {
  target: T;
  n: number;
}

export type FocusableInput = "fileFilter" | "codeSearch" | "composer" | "threadSearch";

interface FocusStore {
  input: FocusRequest<FocusableInput> | null;
  /** A transcript item to scroll to, e.g. after clicking a timeline row. */
  transcriptItem: FocusRequest<{ agentId: AgentId; key: string }> | null;
  focusInput: (target: FocusableInput) => void;
  focusTranscriptItem: (agentId: AgentId, key: string) => void;
}

export const useFocus = create<FocusStore>((set) => ({
  input: null,
  transcriptItem: null,
  focusInput: (target) => set((s) => ({ input: { target, n: (s.input?.n ?? 0) + 1 } })),
  focusTranscriptItem: (agentId, key) =>
    set((s) => ({ transcriptItem: { target: { agentId, key }, n: (s.transcriptItem?.n ?? 0) + 1 } })),
}));
