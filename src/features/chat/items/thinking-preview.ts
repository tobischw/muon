// The one line a thinking block shows until it's opened. Pure.
//
// Settled, it's the opening sentence: summarized thinking leads with what the agent is about to do
// ("Planning the build"), and the rest is a click away. Streaming, it's the newest sentence, so the
// line follows along. Code never makes the cut: fenced and indented blocks, lines that echo a shell
// command, and inline code too long to read at a glance.

const FENCE = /^(?:```|~~~)/;
const RULE = /^(?:[-*_]\s*){3,}$/;
/** A markdown table row: unreadable flattened into a sentence, so the preview skips it. */
const TABLE_ROW = /^\|.*\|$/;
/** Indented code: four spaces or a tab, unless it's a nested list item. */
const INDENTED_CODE = /^(?: {4}|\t)(?!\s*(?:[-*+]|\d+[.)])\s)/;
const ENDS_SENTENCE = /[.!?:;,…]$/;
/** Where one sentence ends and the next begins. */
const SENTENCE_BREAK = /(?<=[.!?…])\s+(?=["'(\[]?[A-Z0-9])/;

/** Longest a settled preview gets: about a line. */
const SETTLED_CHARS = 160;
/** A settled preview takes sentences until it has this much ("Hmm." alone says nothing). */
const MIN_SETTLED_CHARS = 16;
/** A streaming preview takes sentences from the end until it has this much, and at most `LIVE_CHARS`. */
const MIN_LIVE_CHARS = 40;
const LIVE_CHARS = 120;
/** Inline code longer than this reads as a command or a snippet, not a name: it's left out. */
const MAX_INLINE_CODE = 24;

export function thinkingPreview(text: string, live: boolean): string {
  const lines = proseLines(text);
  if (lines.length === 0) return "Thinking";
  // Lines are often headings or list items; a full stop keeps them from running together.
  const sentences = lines.map((line, i) => (i < lines.length - 1 && !ENDS_SENTENCE.test(line) ? `${line}.` : line)).flatMap((line) => line.split(SENTENCE_BREAK));
  return live ? newest(sentences) : opening(sentences, lines[0]);
}

/**
 * Whether the settled line already shows the whole of `text`, so opening the row would only repeat
 * it. Progress updates (a sentence or two of plain text, which models write between tool calls in
 * place of reasoning summaries) often are.
 */
export function previewIsWhole(text: string): boolean {
  const plain = text.trim();
  return plain !== "" && thinkingPreview(text, false) === plain;
}

/** The opening sentence, as written: a heading or first line keeps its own end. */
function opening(sentences: string[], firstLine: string): string {
  let picked = "";
  for (const sentence of sentences) {
    picked = picked ? `${picked} ${sentence}` : sentence;
    if (picked.length >= MIN_SETTLED_CHARS) break;
  }
  // The full stop added between lines isn't the author's.
  if (picked === `${firstLine}.`) picked = firstLine;
  return picked.length <= SETTLED_CHARS ? picked : `${picked.slice(0, SETTLED_CHARS).trimEnd()}…`;
}

/** The newest sentence, with the one before when it has only just begun. */
function newest(sentences: string[]): string {
  let picked = "";
  for (let i = sentences.length - 1; i >= 0 && picked.length < MIN_LIVE_CHARS; i--) {
    picked = picked ? `${sentences[i]} ${picked}` : sentences[i];
  }
  if (picked.length <= LIVE_CHARS) return picked;
  const tail = picked.slice(-LIVE_CHARS);
  return `…${tail.slice(tail.indexOf(" ") + 1)}`;
}

/** The text's prose, one plain line per source line: no code, tables, rules or markdown markers. */
function proseLines(text: string): string[] {
  const out: string[] = [];
  let inFence = false;
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    if (FENCE.test(line)) {
      inFence = !inFence;
      continue;
    }
    if (inFence || !line || RULE.test(line) || TABLE_ROW.test(line) || INDENTED_CODE.test(raw)) continue;
    const plain = stripInlineMarkdown(withoutLongCode(stripBlockPrefix(line)));
    if (plain && plain !== "…" && !echoesCommand(plain)) out.push(plain);
  }
  return out;
}

/** Inline code too long for a glance (`git status --short && git log -3`) becomes "…". */
function withoutLongCode(line: string): string {
  return line.replace(/`+([^`]+)`+/g, (span, code: string) => (code.length > MAX_INLINE_CODE || /&&|;/.test(code) ? "…" : span));
}

/** Programs whose name opening a line, with no sentence around it, means the line is a command. */
const PROGRAMS = new Set(
  "git npm pnpm yarn npx bun bunx deno node python python3 pip cargo rustc go make cd ls cat head tail grep rg sed awk find fd curl wget rm mkdir cp mv touch echo printf export env sudo docker gh brew tsc vitest jest pytest open kill pkill lsof chmod wc jq".split(
    " ",
  ),
);
/** Words a sentence has and a command line doesn't. */
const PROSE_WORDS = /(?:^|\s)(?:the|a|an|I|I'll|I'm|we|to|and|then|so|it|is|this|that|for|with|of|first|now|let's)(?=[\s,.]|$)/;

/** A line that's a shell command rather than a thought about one: `$ npm test`, `git diff --stat`. */
function echoesCommand(line: string): boolean {
  if (/^[$%>]\s/.test(line)) return true;
  const first = line.split(/\s/, 1)[0];
  return PROGRAMS.has(first) && !ENDS_SENTENCE.test(line) && !PROSE_WORDS.test(line.slice(first.length));
}

function stripBlockPrefix(line: string): string {
  let out = line.replace(/^(?:>\s*)+/, "");
  if (/^#{1,6}\s+/.test(out)) {
    out = out.replace(/^#{1,6}\s+/, "").replace(/\s+#+$/, "");
  } else {
    out = out.replace(/^(?:[-*+]|\d+[.)])\s+/, "").replace(/^\[[ xX]\]\s+/, "");
  }
  return out.trim();
}

function stripInlineMarkdown(line: string): string {
  return line
    .replace(/!\[([^\]]*)\]\([^)]+\)/g, "$1")
    .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .replace(/`+([^`]+)`+/g, "$1")
    .replace(/\*\*\*(\S(?:.*?\S)?)\*\*\*/g, "$1")
    .replace(/(?<!\w)___(\S(?:.*?\S)?)___(?!\w)/g, "$1")
    .replace(/\*\*(\S(?:.*?\S)?)\*\*/g, "$1")
    .replace(/(?<!\w)__(\S(?:.*?\S)?)__(?!\w)/g, "$1")
    .replace(/~~(\S(?:.*?\S)?)~~/g, "$1")
    .replace(/(?<!\*)\*(\S(?:[^*]*?\S)?)\*(?!\*)/g, "$1")
    .replace(/(?<!\w)_(\S(?:[^_]*?\S)?)_(?!\w)/g, "$1")
    .replace(/^(?:\*\*|__)(?=\S)/, "")
    .replace(/\s+/g, " ")
    .trim();
}
