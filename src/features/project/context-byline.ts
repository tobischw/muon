// The line above the context document: when it was last updated, and why. Pure.
import type { ProjectContext } from "@/lib/protocol";
import { formatRelative } from "@/lib/format";
import { authorName, type Author } from "@/features/multiplayer/people";

/** A run of byline text; `code` runs were in backticks, like branch names. */
export interface BylinePart {
  text: string;
  code: boolean;
}

/**
 * "Updated after merging `muon/fix-tabs`, 2h ago" for automatic updates, else
 * "Updated 2h ago" (the overview adds who wrote it). Null when there's no reason.
 */
export function updateReason(context: ProjectContext, now: number): BylinePart[] | null {
  if (!context.reason) return null;
  return splitCode(`Updated after ${context.reason}, ${formatRelative(context.updatedAt, now)}`);
}

/** "a `b` c" → a, b (code), c. An unpaired backtick stays as text. */
export function splitCode(text: string): BylinePart[] {
  const pieces = text.split("`");
  if (pieces.length % 2 === 0) return [{ text, code: false }];
  return pieces.map((piece, i) => ({ text: piece, code: i % 2 === 1 })).filter((part) => part.text !== "");
}

/** Who wrote the document by hand, after "by": "you", or their name in a shared project. */
export function writerName(author: Author): string {
  return author.kind === "you" ? "you" : authorName(author);
}
