// When a tool row shows its result summary ("exit 0", "40 lines", "+5"). Pure.
import type { ToolResult } from "@/lib/protocol";

/**
 * Failures and diff counts always show: they say what happened. A routine summary of a step that
 * worked ("exit 0", "40 lines") only adds noise, so it shows when the row is hovered.
 */
export function summaryShows(result: ToolResult): "always" | "hover" {
  return !result.ok || result.patch ? "always" : "hover";
}
