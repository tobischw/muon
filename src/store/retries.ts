// How retried model calls fold into a transcript. Pure, like the reducer that uses it.
import type { StreamedPart } from "@/lib/protocol";
import type { AgentState, TranscriptItem } from "./agents";

type Notice = Extract<TranscriptItem, { kind: "notice" }>;

/**
 * Drops a restarted step's streamed output: `discarded` runs (oldest first) are cut off the
 * newest text and thinking items, newest run first. Items left empty go.
 */
export function dropStreamed(transcript: TranscriptItem[], discarded: StreamedPart[]): TranscriptItem[] {
  const items = transcript.slice();
  for (const part of [...discarded].reverse()) {
    let left = part.length;
    for (let i = items.length - 1; i >= 0 && left > 0; i--) {
      const item = items[i];
      if (item.kind !== part.kind) continue;
      const cut = Math.min(left, item.text.length);
      left -= cut;
      const text = item.text.slice(0, item.text.length - cut);
      if (text) items[i] = { ...item, text };
      else items.splice(i, 1);
    }
  }
  return items;
}

/** A step's retry notice: the newest item when it's one, so each retry updates it instead of stacking. */
export function withRetryNotice(transcript: TranscriptItem[], notice: Notice): TranscriptItem[] {
  const last = transcript.at(-1);
  if (last?.kind === "notice" && last.retryAt !== undefined) {
    return [...transcript.slice(0, -1), { ...notice, key: last.key }];
  }
  return [...transcript, notice];
}

/** The notice a failed turn ended with, where "Retry" goes; null unless the thread's last turn failed. */
export function failedNoticeKey(agent: AgentState): string | null {
  const { kind } = agent.info;
  if ((kind !== "thread" && kind !== "fork") || agent.status !== "failed") return null;
  for (let i = agent.transcript.length - 1; i >= 0; i--) {
    const item = agent.transcript[i];
    if (item.kind === "notice") return item.key;
    if (item.kind === "user") return null;
  }
  return null;
}
