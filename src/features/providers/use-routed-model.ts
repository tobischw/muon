import type { AgentInfo } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import { ranOnText, routedModelLabel, routedProvider } from "./model";

/**
 * The model an agent ran on when smart models gave it a different one than its thread's: a short
 * label, naming the provider when it isn't the thread's, and tooltip words. Null when it ran on the thread's model, or there's no agent (yet).
 */
export function useRoutedModel(info: AgentInfo | null): { label: string; tooltip: string } | null {
  const model = info?.options.model;
  const threadModel = useAgents((s) => (info ? s.agents[info.rootId]?.info.options.model : undefined));
  const label = useWorkspace((s) => (model && threadModel ? routedModelLabel(s.models, model, threadModel) : null));
  const provider = useWorkspace((s) => (model && threadModel ? routedProvider(s.models, model, threadModel) : null));
  const tooltip = useWorkspace((s) => (model && label ? ranOnText(s.models, model, label) : null));
  if (!label || !tooltip) return null;
  // Another provider than the thread's is worth seeing without hovering.
  return { label: provider ? `${label} · ${provider}` : label, tooltip };
}
