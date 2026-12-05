// Widget transcript items, and where each one shows.
import type { TranscriptItem } from "@/store/agents";

export type WidgetItem = Extract<TranscriptItem, { kind: "widget" }>;

/** Pinned widgets show in the agent panel's pinned bar instead of the transcript. */
/**
 * A `show_widget` call whose widget stands for it, like a question card for `ask_user`.
 * A call that failed (an invalid widget) keeps its row, so the error stays visible.
 */
export function isShownAsWidget(item: TranscriptItem): boolean {
  return item.kind === "tool" && item.call.name === "show_widget" && item.result?.ok !== false;
}

export function isPinnedWidget(item: TranscriptItem): item is WidgetItem {
  return item.kind === "widget" && item.widget.pinned;
}
