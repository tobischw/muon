// When a tool row shows its result summary ("exit 0", "40 lines", "+5"). Pure.
import type { ToolResult } from "@/lib/protocol";

/**
 * Failures and diff counts always show: they say what happened. So does what a read cost ("outline ·
 * lines 1–80", "lines 120–180", "unchanged"), quietly, so the user sees agents reading only what they
 * need. Other routine summaries ("exit 0") only add noise, so they show when the row is hovered.
 */
export function summaryShows(result: ToolResult, tool?: string): "always" | "hover" {
  if (!result.ok || result.patch) return "always";
  return tool === "read_file" || tool === "web_search" ? "always" : "hover";
}
