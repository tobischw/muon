import { useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { isActive, isWithin, type AgentState } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { useSelectedAgentId } from "@/features/workspace/tabs-store";
import { AgentRow } from "./AgentRow";

/** An agent's row with its subagents and forks nested below, collapsible. `indent`: see AgentRow. */
export function AgentBranch({
  agent,
  depth,
  indent = 0,
  matchHint,
  projectLabel,
}: {
  agent: AgentState;
  depth: number;
  indent?: number;
  matchHint?: string | null;
  projectLabel?: string | null;
}) {
  const children = useAgents(useShallow((s) => agent.children.map((id) => s.agents[id]).filter(Boolean)));
  const selectedId = useSelectedAgentId();
  const containsSelection = useAgents((s) => selectedId !== null && isWithin(s, agent.info.id, selectedId));
  const [manual, setManual] = useState<boolean | null>(null);

  // Open by default while something below is running or selected; the user's toggle wins.
  const auto = containsSelection || children.some((c) => isActive(c.status));
  const expanded = manual ?? auto;

  return (
    <>
      <AgentRow
        agent={agent}
        depth={depth}
        indent={indent}
        expanded={expanded}
        onToggle={children.length > 0 ? () => setManual(!expanded) : undefined}
        matchHint={matchHint}
        projectLabel={projectLabel}
      />
      {expanded && children.map((child) => <AgentBranch key={child.info.id} agent={child} depth={depth + 1} indent={indent} />)}
    </>
  );
}
