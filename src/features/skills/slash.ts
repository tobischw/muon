// Skills after `/` in the composer, and extensions' prompt commands beside them: when the menu
// opens, what it offers and in what order, what picking one puts in the text, and where a
// message's `/name` tokens are. A skill starts from `/name` at the start of a line; mirrors
// crates/muon-harness/src/skills/invoke.rs. Picking a prompt command puts its text in the
// composer instead. Pure.
import type { SkillInfo, SkillList } from "@/lib/protocol";

/** Rows the menu shows at most. */
export const MAX_SHOWN = 8;

/** The characters a skill's name can hold, `kit:review` included. */
const NAME_CHAR = /[A-Za-z0-9_.:-]/;

/**
 * The skills `/` offers: the ones agents get (not shadowed or turned off) that people may start.
 * Skills only people start (`userOnly`) are offered, since `/` is how they start. A shared
 * project's turns never use anyone's personal skills.
 */
export function offeredSkills(list: SkillList | null): SkillInfo[] {
  if (!list) return [];
  return list.skills.filter((s) => !s.shadowedBy && !s.disabled && s.slash && !(list.shared && s.origin === "personal"));
}

/**
 * The `/query` being typed at `caret`: its `/` must start its line (after spaces or tabs) and the
 * query so far must look like a name. So paths never open it: `a/b`, `see /Users`, `/Users/me/`.
 */
export function slashQuery(text: string, caret: number): { start: number; query: string } | null {
  const head = text.slice(0, caret);
  const match = /(^|\n)[ \t]*\/([A-Za-z0-9_.:-]*)$/.exec(head);
  if (!match) return null;
  return { start: caret - match[2].length - 1, query: match[2] };
}

/** A row of the `/` menu: a skill, or an extension's prompt command (`commands[].slash`). */
export type SlashOption =
  | { kind: "skill"; name: string; description: string; hint: string | null; source: string }
  /** `text` is the prompt, filled in for the composer's thread. */
  | { kind: "command"; name: string; description: string; hint: null; source: string; text: string };

export function skillOption(skill: SkillInfo): SlashOption {
  return { kind: "skill", name: skill.name, description: skill.description, hint: skill.argumentHint ?? null, source: sourceLabel(skill) };
}

/** What a match is ranked on. */
interface Named {
  name: string;
  description: string;
}

/** How well a skill or command matches a query, lower is better; null when it doesn't. */
function rank(skill: Named, query: string): number | null {
  const q = query.toLowerCase();
  const name = skill.name.toLowerCase();
  if (name === q) return 0;
  if (name.startsWith(q)) return 1;
  if (name.split(/[-:_.]/).some((word) => word.startsWith(q))) return 2;
  if (isSubsequence(q, name)) return 3;
  const description = skill.description.toLowerCase();
  if (description.split(/[^\p{L}\p{N}]+/u).some((word) => word.startsWith(q))) return 4;
  if (description.includes(q)) return 5;
  return null;
}

function isSubsequence(query: string, text: string): boolean {
  let at = 0;
  for (const char of text) if (char === query[at]) at++;
  return at === query.length;
}

/**
 * The skills (or rows) matching `query`, best first: the exact name, then names starting with it,
 * then a word of the name starting with it, then its letters in order in the name, then the
 * description. Ties by name. An empty query lists them all, by name.
 */
export function matchSkills<T extends Named>(skills: readonly T[], query: string): T[] {
  return skills
    .map((skill) => ({ skill, rank: rank(skill, query) }))
    .filter((m): m is { skill: T; rank: number } => m.rank !== null)
    .sort((a, b) => a.rank - b.rank || a.skill.name.localeCompare(b.skill.name))
    .slice(0, MAX_SHOWN)
    .map((m) => m.skill);
}

/** Where a skill comes from, said small at the end of its row. */
export function sourceLabel(skill: SkillInfo): string {
  switch (skill.origin) {
    case "project":
      return "Project";
    case "personal":
      return "Personal";
    case "extension":
      // An extension's skills are in a folder named for the extension.
      return skill.folder;
  }
}

/** What a key does while the menu is open. */
export type MenuKey = "next" | "previous" | "pick" | "dismiss";

export function menuKey(key: string): MenuKey | null {
  switch (key) {
    case "ArrowDown":
      return "next";
    case "ArrowUp":
      return "previous";
    case "Enter":
    case "Tab":
      return "pick";
    case "Escape":
      return "dismiss";
    default:
      return null;
  }
}

/** The row active after moving `step` from `active` in a list of `count`, wrapping around. */
export function moveActive(active: number, step: number, count: number): number {
  if (count === 0) return 0;
  return (((active + step) % count) + count) % count;
}

/**
 * Puts `/name ` in place of the `/query` at `start..caret`, along with what's left of the name
 * after the caret; returns the text and where the caret goes.
 */
export function insertSkill(text: string, start: number, caret: number, name: string): { text: string; caret: number } {
  const token = `/${name} `;
  let end = caret;
  while (end < text.length && NAME_CHAR.test(text[end])) end++;
  const after = text.slice(end).replace(/^ /, "");
  return { text: text.slice(0, start) + token + after, caret: start + token.length };
}

/**
 * Puts a prompt command's `prompt` in place of the `/query` at `start..caret`, along with what's
 * left of the name after the caret; the caret goes to its end.
 */
export function insertPrompt(text: string, start: number, caret: number, prompt: string): { text: string; caret: number } {
  let end = caret;
  while (end < text.length && NAME_CHAR.test(text[end])) end++;
  return { text: text.slice(0, start) + prompt + text.slice(end), caret: start + prompt.length };
}

/** A run of a text: plain, or a `/name` token that starts the skill `skill`. */
export interface SkillRun {
  text: string;
  skill: string | null;
}

/**
 * `text` cut into plain runs and `/name` tokens, where a token starts a line (after spaces or
 * tabs), is followed by whitespace or the end, and names one of `names`. `startsLine`: whether
 * `text` itself starts a line, false for a piece that follows other text on its line.
 */
export function splitSkillTokens(text: string, names: ReadonlySet<string>, startsLine = true): SkillRun[] {
  const runs: SkillRun[] = [];
  let from = 0;
  const pattern = /(^|\n)([ \t]*)\/([A-Za-z0-9_.:-]+)(?=\s|$)/g;
  for (const match of text.matchAll(pattern)) {
    if (match.index === 0 && match[1] === "" && !startsLine) continue;
    if (!names.has(match[3])) continue;
    const start = match.index + match[1].length + match[2].length;
    const end = start + 1 + match[3].length;
    if (start > from) runs.push({ text: text.slice(from, start), skill: null });
    runs.push({ text: text.slice(start, end), skill: match[3] });
    from = end;
  }
  if (from < text.length) runs.push({ text: text.slice(from), skill: null });
  return runs;
}
