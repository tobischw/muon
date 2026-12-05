// Which assistant message answered each turn, so the transcript can set it apart. Pure.
import type { TranscriptItem } from "@/store/agents";

/** Items between an answer and the end of its turn that don't take the answer's place. */
// A hook line after the answer (say, a Stop hook that failed) doesn't replace it; one that kept the
// agent working is followed by new steps anyway.
const TRAILING = new Set<TranscriptItem["kind"]>(["thinking", "checkpoint", "notice", "compacted", "hook"]);

type UserItem = Extract<TranscriptItem, { kind: "user" }>;

/**
 * The text items that end a finished turn, each with the user message it answers. An answer is
 * the last prose before a turn ends or the agent finishes, with no tool call, question or other
 * step after it; a turn that ended on a step (or was stopped mid-step) has none. The question is
 * the user message that started the turn, or null when the transcript has none (e.g. a context agent).
 */
export function finalAnswers(items: readonly TranscriptItem[]): Map<string, UserItem | null> {
  const answers = new Map<string, UserItem | null>();
  let question: UserItem | null = null;
  items.forEach((item, index) => {
    if (item.kind === "user") question = item;
    if (item.kind !== "turnEnd" && item.kind !== "outcome") return;
    for (let i = index - 1; i >= 0; i--) {
      const before = items[i];
      if (TRAILING.has(before.kind)) continue;
      if (before.kind === "text" && before.text.trim()) answers.set(before.key, question);
      break;
    }
  });
  return answers;
}
