// Where a `suggest_layout` call shows in the transcript. Pure.
import type { TranscriptItem } from "@/store/agents";

/**
 * A `suggest_layout` call that suggested something: the layout line after it stands for it, like a
 * widget for `show_widget`. A refused call keeps its row, so the error stays visible.
 */
export function isShownAsLayoutLine(item: TranscriptItem): boolean {
  return item.kind === "tool" && item.call.name === "suggest_layout" && item.result?.ok !== false;
}
