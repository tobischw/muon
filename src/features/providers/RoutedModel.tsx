import { useAgents } from "@/store/agents-store";
import type { AgentInfo } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";
import { routedModelLabel } from "./model";

/** The model an agent ran on, quietly, when smart models gave it a different one than its thread's. */
export function RoutedModel({ info }: { info: AgentInfo }) {
  const threadModel = useAgents((s) => s.agents[info.rootId]?.info.options.model);
  const label = useWorkspace((s) => (threadModel ? routedModelLabel(s.models, info.options.model, threadModel) : null));
  if (!label) return null;
  return (
    <span className="shrink-0 truncate text-xs text-muted-foreground" title={`Ran on ${info.options.model}`}>
      {label}
    </span>
  );
}
