const FENCE_OR_RULE = /^(?:(?:```|~~~).*|(?:[-*_]\s*){3,})$/;

/** One-line preview for a thinking block: the latest line while streaming, the first line once settled. */
export function thinkingPreview(text: string, live: boolean): string {
  const lines = text.split(/\r?\n/);
  const ordered = live ? lines.reverse() : lines;
  for (const raw of ordered) {
    const trimmed = raw.trim();
    if (!trimmed || FENCE_OR_RULE.test(trimmed)) continue;
    const plain = stripInlineMarkdown(stripBlockPrefix(trimmed));
    if (plain) return plain;
  }
  return "Thinking";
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
