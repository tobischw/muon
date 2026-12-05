// Live output arrives in chunks tagged with byte offsets; a view that loaded the log up to some
// offset uses them to skip what it already has and to notice when it missed something.
import type { ProcessLog } from "@/lib/protocol";

export interface OutputChunk {
  offset: number;
  end: number;
  text: string;
}

/** `skip`: already shown; `append`: continues exactly where the view is; `gap`: bytes were missed, reload. */
export type ChunkFit = "skip" | "append" | "gap";

export function fitChunk(have: number, chunk: OutputChunk): ChunkFit {
  if (chunk.end <= have) return "skip";
  if (chunk.offset === have) return "append";
  // The engine flushes at the same boundaries it reports in `ProcessLog.end`, so a chunk that
  // starts before `have` but ends after it can only mean a reload raced it: start over.
  return "gap";
}

/** The note shown where long output was cut between its start and its latest part. */
function omittedNote(bytes: number): string {
  return `… ${formatBytes(bytes)} omitted …`;
}

/** The log as terminal text: head, the omission note (dimmed) when something was dropped, tail. */
export function logText(log: ProcessLog): string {
  if (log.omitted === 0) return log.head + log.tail;
  const breakBefore = log.head.endsWith("\n") || log.head === "" ? "" : "\r\n";
  return `${log.head}${breakBefore}\x1b[2m${omittedNote(log.omitted)}\x1b[22m\r\n${log.tail}`;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}
