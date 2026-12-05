// Which change a diff tab shows, and how that becomes the tab's identity and title. Pure.

/**
 * A diff tab's change. Without one, a file against where its thread started (live).
 * `turn`: what one turn changed, between checkpoints. `callId`: one edit or write in the
 * transcript. `itemKey` + `block`: the `block`-th fenced diff in a text or thinking item.
 */
export type DiffSource = { turn: number } | { callId: string } | { itemKey: string; block: number };

/** Appended to a diff tab's key: one tab per file and step. */
export function diffSourceKey(source: DiffSource | undefined): string {
  if (!source) return "";
  if ("turn" in source) return `@turn${source.turn}`;
  if ("callId" in source) return `@call:${source.callId}`;
  return `@item:${source.itemKey}#${source.block}`;
}

/** Said after the file name in the tab's title. */
export function diffSourceLabel(source: DiffSource | undefined): string {
  if (!source) return "changes";
  if ("turn" in source) return `turn ${source.turn}`;
  return "edit";
}
