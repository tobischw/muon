import type { ReactNode } from "react";
import { guideLeft, STEM_GAP } from "./tree";

/** How far right the curve reaches, ending just before the child's glyph. */
const ELBOW_W = 9;

interface TreeChildProps {
  /** The parent row's level: the line drops from under its glyph. */
  level: number;
  /** The last child ends the line at its curve; others keep it going to the next. */
  last: boolean;
  /** Where the child's glyph sits from the top of its row, so the curve meets it. */
  glyphY: number;
  children: ReactNode;
}

/**
 * One child in the tree, joined to its parent by a thin line that curves into the child's glyph
 * (╰). The line continues past every child but the last.
 */
export function TreeChild({ level, last, glyphY, children }: TreeChildProps) {
  const left = guideLeft(level);
  return (
    <div className="relative">
      {!last && (
        // On to the next sibling, across the gap between rows.
        <span aria-hidden className="pointer-events-none absolute top-0 -bottom-1 w-px bg-tree-line" style={{ left }} />
      )}
      <span
        aria-hidden
        className="pointer-events-none absolute top-0 rounded-bl-[6px] border-b border-l border-tree-line"
        style={{ left, width: ELBOW_W, height: glyphY }}
      />
      {children}
    </div>
  );
}

interface ParentStemProps {
  /** The parent row's tree level: the stem runs down under its glyph. */
  level: number;
  /** The parent glyph's center, from the row's top. */
  glyphY: number;
  /** The space between the row and its children's block, which the stem bridges. */
  gap: number;
}

/**
 * The start of a parent's guide line, drawn inside the parent row: from just below its glyph to
 * the row's bottom, where the children's lines continue it. Without it the line would only begin
 * below the row, leaving a gap under a row with a second line.
 */
export function ParentStem({ level, glyphY, gap }: ParentStemProps) {
  return (
    <span
      aria-hidden
      className="pointer-events-none absolute w-px bg-tree-line"
      style={{ left: guideLeft(level), top: glyphY + STEM_GAP, bottom: -gap }}
    />
  );
}
