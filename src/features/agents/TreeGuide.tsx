import type { ReactNode } from "react";
import { guideLeft } from "./tree";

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
