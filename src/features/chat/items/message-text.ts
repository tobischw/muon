// The user's own text, split into plain runs and code. Only backticks mean something here:
// a person's `*` or `#` is what they typed, not Markdown. Pure.

export type MessagePart =
  | { kind: "text"; text: string }
  | { kind: "code"; text: string }
  | { kind: "block"; text: string; language: string | null };

/** Fenced blocks (```lang … ```) first, then `inline code` in the text between them. */
export function parseMessage(text: string): MessagePart[] {
  const parts: MessagePart[] = [];
  const fence = /```([\w+#.-]*)[^\S\n]*\n?([\s\S]*?)(?:\n?```|$)/g;
  let last = 0;
  for (const match of text.matchAll(fence)) {
    parts.push(...inline(text.slice(last, match.index)));
    parts.push({ kind: "block", text: match[2], language: match[1] || null });
    last = match.index + match[0].length;
  }
  parts.push(...inline(text.slice(last)));
  return parts;
}

/** `code` spans; a lone backtick, or one spanning lines, stays as typed. */
function inline(text: string): MessagePart[] {
  const parts: MessagePart[] = [];
  let last = 0;
  for (const match of text.matchAll(/`([^`\n]+)`/g)) {
    if (match.index > last) parts.push({ kind: "text", text: text.slice(last, match.index) });
    parts.push({ kind: "code", text: match[1] });
    last = match.index + match[0].length;
  }
  if (last < text.length) parts.push({ kind: "text", text: text.slice(last) });
  return parts;
}
