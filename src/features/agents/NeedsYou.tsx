import { useShallow } from "zustand/react/shallow";
import { selectNeedsYou } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { useActiveProject } from "@/features/workspace/tabs-store";
import { AgentRow } from "./AgentRow";

/** Agents blocked on the user, listed above everything else. Plain: the status glyphs carry the color. */
export function NeedsYou() {
  const projectId = useActiveProject();
  const waiting = useAgents(useShallow((s) => selectNeedsYou(s, projectId)));
  if (waiting.length === 0) return null;

  return (
    <section className="mb-2 border-b pb-2">
      <h2 className="flex items-center gap-1.5 px-4 pt-1 pb-1 text-xs text-muted-foreground">
        Waiting on you
        <span className="tabular-nums">{waiting.length}</span>
      </h2>
      {waiting.map((agent) => (
        <AgentRow key={agent.info.id} agent={agent} depth={0} />
      ))}
    </section>
  );
}
