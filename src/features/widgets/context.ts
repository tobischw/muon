import { createContext, useContext } from "react";
import type { AgentId, JsonValue, Widget } from "@/lib/protocol";
import type { WidgetRun } from "@/store/agents";

export type SubmitState = "idle" | "sending" | "sent";

/** What every node of a rendered widget can reach: its agent, its inputs' values, and its actions. */
export interface WidgetState {
  agentId: AgentId;
  widget: Widget;
  runs: Readonly<Record<string, WidgetRun>>;
  /** An input's submitted value once sent, else the user's edit; read it through the node (see values.ts). */
  raw: (id: string) => JsonValue | undefined;
  setValue: (id: string, value: JsonValue) => void;
  /** Sent: inputs show what was submitted and can't change. */
  readOnly: boolean;
  submit: () => void;
  submitState: SubmitState;
  /** Smaller controls and tighter spacing, for the pinned card. */
  compact: boolean;
}

export const WidgetContext = createContext<WidgetState | null>(null);

export function useWidget(): WidgetState {
  const state = useContext(WidgetContext);
  if (!state) throw new Error("useWidget outside a widget");
  return state;
}
