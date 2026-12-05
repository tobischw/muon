import { useShallow } from "zustand/react/shallow";
import { useAgents } from "@/store/agents-store";
import { AgentRow } from "@/features/agents/AgentRow";
import { SECTION_HEADER } from "@/features/agents/section";
import { useActiveProject } from "@/features/workspace/tabs-store";
import { selectScheduledThreads } from "./schedule";

/** Scheduled threads that haven't started, near the top of the sidebar; blocked ones first. */
export function ScheduledThreads() {
  const projectId = useActiveProject();
  const scheduled = useAgents(useShallow((s) => selectScheduledThreads(s, projectId)));
  if (scheduled.length === 0) return null;

  return (
    <section className="mx-2 mb-2 flex flex-col gap-1 border-b pb-2">
      <h2 className={SECTION_HEADER}>
        Scheduled
        <span className="tabular-nums">{scheduled.length}</span>
      </h2>
      {scheduled.map((agent) => (
        <AgentRow key={agent.info.id} agent={agent} depth={0} />
      ))}
    </section>
  );
}
