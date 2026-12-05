// The color that marks an external agent's mentions, declared by the agent or picked for it.
import type { CSSProperties } from "react";
import { agentColor } from "@/features/agents/status";

/** Its declared color, else one of the agent colors, the same one every time for its id. */
export function participantColor(agent: { id: string; color?: string | null }): string {
  if (agent.color) return agent.color;
  let hash = 0;
  for (const char of agent.id) hash = (hash * 31 + char.charCodeAt(0)) | 0;
  return agentColor(Math.abs(hash));
}

/**
 * A mention: a light highlight and an underline in the agent's color. It adds no padding, so the
 * composer's highlight layer stays aligned with the text in the textarea above it.
 */
export function mentionStyle(color: string): CSSProperties {
  return {
    backgroundColor: `color-mix(in oklab, ${color} 18%, transparent)`,
    textDecorationLine: "underline",
    textDecorationColor: color,
    textDecorationThickness: "1.5px",
    textUnderlineOffset: "3px",
    borderRadius: "3px",
  };
}
