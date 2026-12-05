// Live process output from the engine. Every process keeps its latest visible line (for compact
// previews); open terminal views subscribe to the raw chunks of the one process they show.
import type { UnlistenFn } from "@tauri-apps/api/event";
import { create } from "zustand";
import { onEngineEvent } from "@/lib/api";
import type { ProcessId } from "@/lib/protocol";
import { lastVisibleLine } from "./ansi";
import type { OutputChunk } from "./chunks";

interface OutputState {
  lastLines: Record<ProcessId, string>;
}

const useOutput = create<OutputState>(() => ({ lastLines: {} }));

type Listener = (chunk: OutputChunk) => void;
const listeners = new Map<ProcessId, Set<Listener>>();

/** Starts following output; call once at boot. Resolves to the unsubscribe function. */
export function followProcessOutput(): Promise<UnlistenFn> {
  return onEngineEvent((event) => {
    if (event.type !== "processOutput") return;
    const { processId, offset, end, text } = event;
    const line = lastVisibleLine(text);
    if (line !== null && useOutput.getState().lastLines[processId] !== line) {
      useOutput.setState((s) => ({ lastLines: { ...s.lastLines, [processId]: line } }));
    }
    listeners.get(processId)?.forEach((listener) => listener({ offset, end, text }));
  });
}

/** Calls `listener` with each new chunk of `processId`'s output. Returns the unsubscribe function. */
export function subscribeOutput(processId: ProcessId, listener: Listener): () => void {
  const set = listeners.get(processId) ?? new Set();
  set.add(listener);
  listeners.set(processId, set);
  return () => {
    set.delete(listener);
    if (set.size === 0) listeners.delete(processId);
  };
}

/** The latest visible line a process printed since boot, or null. */
export function useLastLine(processId: ProcessId): string | null {
  return useOutput((s) => s.lastLines[processId] ?? null);
}
