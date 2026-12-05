// The threads sidebar's shared geometry and row surfaces, so rows, folders and guides line up.

/** How far each tree level indents. */
export const TREE_INDENT = 18;

/**
 * Where the guide line for the children of a row at `level` sits: under that row's glyph
 * (the row's 8px padding plus half the 14px glyph).
 */
export function guideLeft(level: number): number {
  return level * TREE_INDENT + 15;
}

/** A top-level thread or folder row's glyph center, from the row's top (its 8px padding plus half a line). */
export const TOP_GLYPH_Y = 19;

/** A subagent or fork row's glyph center, from the row's top (its 6px padding plus half a line). */
export const SUBAGENT_GLYPH_Y = 16;

/** A folder row's icon center: the row is 32px tall and centers it. */
export const FOLDER_ICON_Y = 16;

/** Where a parent's guide line starts below its glyph's center: just clear of the 14px glyph. */
export const STEM_GAP = 9;

/** A folder's name, Done's too: a quiet header, a step below thread titles. */
export const FOLDER_NAME = "text-sm font-medium leading-5 text-foreground/75";

/** A row's soft, rounded surface: a faint shade on hover or with its menu open, a little more when selected. */
export function rowSurface(selected: boolean): string {
  return selected
    ? "rounded-lg bg-foreground/[0.055] transition-colors"
    : "rounded-lg transition-colors hover:bg-foreground/[0.03] data-[state=open]:bg-foreground/[0.03]";
}

/** Keyboard focus on a row's button: a ring inside the row's rounded shape. */
export const ROW_FOCUS = "rounded-lg outline-none focus-visible:ring-2 focus-visible:ring-ring/60 focus-visible:ring-inset";
