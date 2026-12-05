// The agent's own `collapse_steps` call. Its own module so the fold finders can share it. Pure.
import type { ToolCall } from "@/lib/protocol";

const COLLAPSE_TOOL = "collapse_steps";

export function isCollapseCall(call: ToolCall): boolean {
  return call.name === COLLAPSE_TOOL;
}
