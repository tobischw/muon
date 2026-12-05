// Splits Markdown into top-level blocks that parse the same alone as together, so a reply being
// streamed re-parses only its last block instead of everything written so far. Pure.

/** A link reference or footnote definition can be used anywhere in the text: then it can't be split. */
const DEFINITION = /^ {0,3}\[[^\]]+\]:/m;
const FENCE = /^ {0,3}(`{3,}|~{3,})/;
const LIST_ITEM = /^([*+-]|\d{1,9}[.)])(\s|$)/;

/**
 * The text's blocks, split at blank lines outside fenced code where what follows starts afresh:
 * at the line's start, and not a list item (a blank line can sit between items of one list).
 * Joined with blank lines, they give back the text, less the blank lines between them.
 */
export function markdownBlocks(text: string): string[] {
  if (DEFINITION.test(text)) return [text];
  const lines = text.split("\n");
  const blocks: string[] = [];
  let start = 0;
  let fence: string | null = null;
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    const marker = FENCE.exec(line)?.[1];
    if (marker && (fence === null || (marker[0] === fence[0] && marker.length >= fence.length))) {
      fence = fence === null ? marker : null;
      continue;
    }
    if (fence !== null || line.trim() !== "") continue;
    let next = i + 1;
    while (next < lines.length && lines[next].trim() === "") next++;
    const following = lines[next];
    if (following === undefined || /^\s/.test(following) || LIST_ITEM.test(following)) continue;
    if (i > start) blocks.push(lines.slice(start, i).join("\n"));
    start = next;
    i = next - 1;
  }
  if (start < lines.length) blocks.push(lines.slice(start).join("\n"));
  return blocks;
}
