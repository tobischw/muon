const FENCE_OR_RULE = /^(?:(?:```|~~~).*|(?:[-*_]\s*){3,})$/;
/** A markdown table row: unreadable flattened into a sentence, so the preview skips it. */
const TABLE_ROW = /^\|.*\|$/;
const ENDS_SENTENCE = /[.!?:;,…]$/;

/** How much of a thinking block its preview holds: a few wrapped lines' worth. */
const PREVIEW_CHARS = 280;

/**
 * A short plain-text preview of a thinking block, wrapped over a few lines: its opening once
 * settled, its latest lines while streaming. Markdown markers, fences and rules are left out.
 */
export function thinkingPreview(text: string, live: boolean): string {
  const plain = text
    .split(/\r?\n/)
    .map((raw) => raw.trim())
    .filter((line) => line && !FENCE_OR_RULE.test(line) && !TABLE_ROW.test(line))
    .map((line) => stripInlineMarkdown(stripBlockPrefix(line)))
    .filter(Boolean);
  if (plain.length === 0) return "Thinking";
  // Streaming, the newest lines matter: take lines from the end until there's enough.
  const picked: string[] = [];
  let length = 0;
  for (const line of live ? [...plain].reverse() : plain) {
    picked.push(line);
    length += line.length + 1;
    if (length >= PREVIEW_CHARS) break;
  }
  // Lines are often headings or list items; a full stop keeps them from running together.
  const joined = (live ? picked.reverse() : picked).map((line, i, all) => (i < all.length - 1 && !ENDS_SENTENCE.test(line) ? `${line}.` : line)).join(" ");
  if (joined.length <= PREVIEW_CHARS) return joined;
  return live ? `…${joined.slice(-PREVIEW_CHARS).trimStart()}` : `${joined.slice(0, PREVIEW_CHARS).trimEnd()}…`;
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
