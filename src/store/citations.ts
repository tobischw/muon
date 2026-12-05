// How a provider's citations fold into a transcript. Pure, like the reducer that uses it.
import type { WebSource } from "@/lib/protocol";
import type { TranscriptItem } from "./agents";

/** Pages cited by the text before offset `at` of an answer (UTF-16, as JS strings count). */
export interface Citation {
  at: number;
  sources: WebSource[];
}

/**
 * Marks `sources` as cited by the end of the answer being written: the newest text item since the
 * user last spoke (a search row may have come after it). Unchanged when the agent wrote nothing.
 */
export function withCitation(transcript: TranscriptItem[], sources: WebSource[]): TranscriptItem[] {
  for (let i = transcript.length - 1; i >= 0; i--) {
    const item = transcript[i];
    if (item.kind === "user") break;
    if (item.kind !== "text") continue;
    const citation = { at: item.text.length, sources };
    const items = transcript.slice();
    items[i] = { ...item, citations: [...(item.citations ?? []), citation] };
    return items;
  }
  return transcript;
}
