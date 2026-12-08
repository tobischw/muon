import { useEffect, useState } from "react";
import { api } from "@/lib/api";
import type { ProcessId } from "@/lib/protocol";
import { fitChunk, logText, type OutputChunk } from "./chunks";
import { subscribeOutput } from "./output-store";
import type { TerminalHandle } from "./terminal/Terminal";

/**
 * Feeds a process's output into a terminal: everything so far, then live chunks. Chunks that
 * arrive while the log loads wait for it; a gap (missed chunks) reloads from scratch. Answers
 * whether anything has been written yet (null while the log first loads), so the view can say so.
 */
export function useProcessFeed(processId: ProcessId, terminal: TerminalHandle | null): boolean | null {
  const [hasOutput, setHasOutput] = useState<boolean | null>(null);
  useEffect(() => {
    if (!terminal) return;
    setHasOutput(null);
    /** Byte offset shown so far; null while (re)loading. */
    let have: number | null = null;
    let waiting: OutputChunk[] = [];
    // Bumped by every load, so a slower earlier load can't write over a newer one.
    let generation = 0;

    const accept = (chunk: OutputChunk) => {
      if (have === null) {
        waiting.push(chunk);
        return;
      }
      const fit = fitChunk(have, chunk);
      if (fit === "append") {
        terminal.write(chunk.text);
        have = chunk.end;
        if (chunk.text.length > 0) setHasOutput(true);
      } else if (fit === "gap") {
        void load();
      }
    };

    const load = async () => {
      const current = ++generation;
      have = null;
      waiting = [];
      try {
        const log = await api.processOutput(processId);
        if (current !== generation) return;
        terminal.reset();
        const text = logText(log);
        terminal.write(text);
        have = log.end;
        setHasOutput(text.length > 0);
      } catch (err) {
        if (current !== generation) return;
        terminal.write(`\x1b[2mOutput isn't available: ${String(err)}\x1b[22m\r\n`);
        return;
      }
      const queued = waiting;
      waiting = [];
      queued.forEach(accept);
    };

    const unsubscribe = subscribeOutput(processId, accept);
    void load();
    return () => {
      generation++;
      unsubscribe();
    };
  }, [processId, terminal]);
  return hasOutput;
}
