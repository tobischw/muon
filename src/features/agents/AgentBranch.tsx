import { useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { isActive, isWithin, type AgentState } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { useSelectedAgentId } from "@/features/workspace/tabs-store";
import { AgentRow } from "./AgentRow";
import { TreeChild } from "./TreeGuide";

/** A subagent or fork row's glyph center, from the row's top (its 6px padding plus half a line). */
const SUBAGENT_GLYPH_Y = 16;

/**
 * An agent's row with its subagents and forks nested below, collapsible, each joined to it by a
 * thin line that curves into its glyph.
 * The group is one block, so lists can space groups further apart than the rows within them.
 * `indent`: see AgentRow.
 */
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
    <div className="flex flex-col gap-px">
      <AgentRow
        agent={agent}
        depth={depth}
        indent={indent}
        expanded={expanded}
        onToggle={children.length > 0 ? () => setManual(!expanded) : undefined}
        matchHint={matchHint}
        projectLabel={projectLabel}
      />
      {expanded && children.length > 0 && (
        <div className="relative flex flex-col gap-px">
          {children.map((child, i) => (
            <TreeChild key={child.info.id} level={depth + indent} last={i === children.length - 1} glyphY={SUBAGENT_GLYPH_Y}>
              <AgentBranch agent={child} depth={depth + 1} indent={indent} />
            </TreeChild>
          ))}
        </div>
      )}
    </div>
  );
}
