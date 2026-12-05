// A thread view is one column. The transcript and its live line, the stack of docks above the
// composer (pinned widgets, processes, tasks) and the composer all take their edges from here, so leading icons start on one line and
// right-aligned meta (a step's summary, "Esc to stop", the task count) ends on one line.

/** Centered: up to 48rem wide inside a 1rem gutter. Bordered boxes (the docks, the composer) fill it. */
export const COLUMN = "mx-auto w-full max-w-[50rem] px-4";

/**
 * Where content starts inside the column: a box's 1px border plus its 1rem padding. Rows that
 * aren't in a box pad by this, inside `COLUMN`, to line up with the boxes' contents.
 */
export const COLUMN_INSET = "px-[17px]";
