// Widget transcript items, and where each one shows.
import type { TranscriptItem } from "@/store/agents";

export type WidgetItem = Extract<TranscriptItem, { kind: "widget" }>;

/**
 * A `show_widget` call whose widget stands for it, like a question card for `ask_user`.
 * A call that failed (an invalid widget) keeps its row, so the error stays visible.
 * A call that removed a widget is hidden too: the widget going away says it.
 */
export function isShownAsWidget(item: TranscriptItem): boolean {
  return item.kind === "tool" && item.call.name === "show_widget" && item.result?.ok !== false;
}

/** Pinned widgets show in the pinned card above the composer instead of the transcript. */
export function isPinnedWidget(item: TranscriptItem): item is WidgetItem {
  return item.kind === "widget" && item.widget.pinned;
}

/** Its agent is blocked until the user submits it. */
export function isWaiting(item: WidgetItem): boolean {
  return item.widget.waiting && item.submitted === null;
}

/** The user can dismiss a pinned widget, unless its agent is blocked waiting for them to submit it. */
export function canDismiss(item: WidgetItem): boolean {
  return item.widget.pinned && !isWaiting(item);
}
