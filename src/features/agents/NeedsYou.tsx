import { useShallow } from "zustand/react/shallow";
import { selectNeedsYou } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { useActiveProject } from "@/features/workspace/tabs-store";
import { AgentRow } from "./AgentRow";
import { SECTION_HEADER } from "./section";

/** Agents blocked on the user, listed above everything else. Plain: the status glyphs carry the color. */
export function NeedsYou() {
  const projectId = useActiveProject();
  const waiting = useAgents(useShallow((s) => selectNeedsYou(s, projectId)));
  if (waiting.length === 0) return null;

  return (
    <section className="mx-2 mb-2 flex flex-col gap-1 border-b pb-2">
      <h2 className={SECTION_HEADER}>
        Waiting on you
        <span className="tabular-nums">{waiting.length}</span>
      </h2>
      {waiting.map((agent) => (
        <AgentRow key={agent.info.id} agent={agent} depth={0} />
      ))}
    </section>
  );
}
