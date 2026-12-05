// @-mentions of external agents in a draft: what the composer completes, and who a message would
// be shared with. Mirrors crates/muon-core/src/engine/external/mentions.rs.
import type { ExternalAgentSummary } from "@/lib/protocol";

/** `@agent` addresses the thread's own agent. */
export const THREAD_AGENT = "agent";

/** The part of an agent's id after the extension, also accepted after `@`. */
export function shortId(id: string): string {
  return id.slice(id.lastIndexOf("/") + 1);
}

const WORD = /[\p{L}\p{N}_]/u;

/** What a mention can name: an agent summary or a participant. */
export interface Mentionable {
  id: string;
  name: string;
}

/** One `@Name` in a text: where it is, `@` included, and who it names. */
export interface MentionRange<T extends Mentionable> {
  start: number;
  end: number;
  agent: T;
}

/** Every `@Name` or `@id` in `text` that names one of `agents`, in order. */
export function mentionRanges<T extends Mentionable>(text: string, agents: readonly T[]): MentionRange<T>[] {
  const ranges: MentionRange<T>[] = [];
  for (let at = text.indexOf("@"); at !== -1; at = text.indexOf("@", at + 1)) {
    const before = text[at - 1];
    if (before !== undefined && (WORD.test(before) || before === "." || before === "@")) continue;
    const rest = text.slice(at + 1).toLowerCase();
    let best: { agent: T | null; length: number } | null = null;
    const candidates: [T | null, string][] = [
      ...agents.flatMap((a): [T, string][] => [
        [a, a.name],
        [a, shortId(a.id)],
      ]),
      [null, THREAD_AGENT],
    ];
    for (const [agent, name] of candidates) {
      if (!name || !rest.startsWith(name.toLowerCase())) continue;
      const next = rest[name.length];
      if (next !== undefined && (WORD.test(next) || next === "-")) continue;
      if (!best || name.length > best.length) best = { agent, length: name.length };
    }
    if (best?.agent) ranges.push({ start: at, end: at + 1 + best.length, agent: best.agent });
  }
  return ranges;
}

/** `text` cut into plain runs and mentions, for marking the mentions. */
export function splitMentions<T extends Mentionable>(
  text: string,
  agents: readonly T[],
): { text: string; agent: T | null }[] {
  const parts: { text: string; agent: T | null }[] = [];
  let from = 0;
  for (const { start, end, agent } of mentionRanges(text, agents)) {
    if (start > from) parts.push({ text: text.slice(from, start), agent: null });
    parts.push({ text: text.slice(start, end), agent });
    from = end;
  }
  if (from < text.length) parts.push({ text: text.slice(from), agent: null });
  return parts;
}

/** The external agents `text` mentions, in the order first mentioned. */
export function mentionedAgents<T extends Mentionable>(text: string, agents: readonly T[]): T[] {
  return [...new Set(mentionRanges(text, agents).map((r) => r.agent))];
}

/** The `@query` being typed at `caret`, if any: where its `@` is and what follows it. */
export function mentionQuery(text: string, caret: number): { start: number; query: string } | null {
  const head = text.slice(0, caret);
  const match = /(^|[^\p{L}\p{N}_.@])@([\p{L}\p{N}_-]*)$/u.exec(head);
  if (!match) return null;
  return { start: caret - match[2].length - 1, query: match[2] };
}

/** Agents whose name or id starts with (then contains) `query`, best first. */
export function matchAgents(agents: readonly ExternalAgentSummary[], query: string): ExternalAgentSummary[] {
  const q = query.toLowerCase();
  const starts = agents.filter((a) => a.name.toLowerCase().startsWith(q) || shortId(a.id).startsWith(q));
  const contains = agents.filter((a) => !starts.includes(a) && a.name.toLowerCase().includes(q));
  return [...starts, ...contains];
}

/** Replaces the `@query` at `start..caret` with `@Name `; returns the text and where the caret goes. */
export function insertMention(text: string, start: number, caret: number, name: string): { text: string; caret: number } {
  const token = `@${name} `;
  const after = text.slice(caret).replace(/^ /, "");
  return { text: text.slice(0, start) + token + after, caret: start + token.length };
}

/** Mentioned agents that aren't in the thread yet: sending to them needs the user's consent first. */
export function needingConsent(
  text: string,
  agents: readonly ExternalAgentSummary[],
  joined: readonly string[],
): ExternalAgentSummary[] {
  return mentionedAgents(text, agents).filter((a) => !joined.includes(a.id));
}

/** "River", "River and Mika", "River, Mika and Ada". */
export function listNames(names: readonly string[]): string {
  if (names.length <= 1) return names[0] ?? "";
  return `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
}
