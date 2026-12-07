import { useShallow } from "zustand/react/shallow";
import { useAgents } from "@/store/agents-store";
import { useActiveProject } from "@/features/workspace/tabs-store";
import { LetIn } from "@/features/multiplayer/LetIn";
import { useViewer } from "@/features/multiplayer/use-people";
import { AgentBranch } from "./AgentBranch";
import { threadsNeedingYou } from "./needs-you";
import { SECTION_HEADER } from "./section";

/**
 * Threads blocked on the user, listed above everything else with their subagents. They leave
 * their place in the tree meanwhile, so each shows once. Plain: the status glyphs carry the color.
 */
export function NeedsYou() {
  const projectId = useActiveProject();
  const viewer = useViewer(projectId);
  const threads = useAgents(useShallow((s) => threadsNeedingYou(s, projectId, viewer)));
  if (threads.length === 0) return <LetIn projectId={projectId} />;

  return (
    <>
      <LetIn projectId={projectId} />
      <section className="mx-2 mb-2 flex flex-col gap-1 border-b pb-2">
        <h2 className={SECTION_HEADER}>
          Waiting on you
          <span className="tabular-nums">{threads.length}</span>
        </h2>
        {threads.map((thread) => (
          <AgentBranch key={thread.info.id} agent={thread} depth={0} />
        ))}
      </section>
    </>
  );
}
