import { useActiveProject } from "@/features/workspace/tabs-store";
import { useAgents } from "@/store/agents-store";
import { AgentRow } from "./AgentRow";
import { latestContextAgent, useContextRow } from "./context-row-store";

/** The project context, always at the top of the threads list unless hidden from its right-click menu. */
export function PinnedContextRow() {
  const projectId = useActiveProject();
  const agent = useAgents((s) => latestContextAgent(s.agents, projectId));
  const hidden = useContextRow((s) => (projectId ? s.hidden[projectId] === true : false));
  if (!agent || hidden) return null;
  return (
    <div className="px-2 pb-1">
      <AgentRow agent={agent} depth={0} />
    </div>
  );
}
