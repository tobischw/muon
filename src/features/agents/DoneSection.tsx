import { useMemo } from "react";
import { ChevronRight } from "lucide-react";
import { useShallow } from "zustand/react/shallow";
import { Collapse } from "@/components/Collapse";
import type { AgentId, ProjectId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { selectDoneThreads, type AgentState } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { AgentBranch } from "./AgentBranch";
import { useDone } from "./done-store";
import { SECTION_HEADER } from "./section";
import { ROW_FOCUS } from "./tree";
import { sortThreads, type ThreadSort } from "./thread-sort";

interface DoneSectionProps {
  projectId: ProjectId | null;
  sort: ThreadSort;
  /** Filtered Done threads when searching; overrides the project's full Done list. */
  threadsOverride?: readonly AgentState[];
  /** Always expanded while searching so Done matches are visible right away. */
  forceOpen?: boolean;
  matchHints?: ReadonlyMap<AgentId, string | null>;
}

/** Threads moved to Done, collapsed below the active ones; sorted by the active sort mode. */
export function DoneSection({ projectId, sort, threadsOverride, forceOpen = false, matchHints }: DoneSectionProps) {
  const allDone = useAgents(useShallow((s) => selectDoneThreads(s, projectId)));
  const agents = useAgents((s) => s.agents);
  const storedOpen = useDone((s) => s.sectionOpen);
  const setOpen = useDone((s) => s.setSectionOpen);
  const threads = useMemo(
    () => sortThreads(threadsOverride ?? allDone, sort, agents, { done: true }),
    [threadsOverride, allDone, sort, agents],
  );
  const open = forceOpen || storedOpen;
  if (threads.length === 0) return null;

  return (
    <section className="mt-4 flex flex-col">
      <button
        type="button"
        aria-expanded={open}
        onClick={() => !forceOpen && setOpen(!storedOpen)}
        className={cn("group rounded-lg hover:text-foreground", SECTION_HEADER, ROW_FOCUS)}
      >
        Done
        <span className="tabular-nums">{threads.length}</span>
        <ChevronRight className={cn("size-3.5 opacity-70 transition-transform", open && "rotate-90")} />
      </button>
      <Collapse open={open}>
        <div className="mt-1 flex flex-col gap-1 opacity-70">
          {threads.map((thread) => (
            <AgentBranch
              key={thread.info.id}
              agent={thread}
              depth={0}
              matchHint={matchHints?.get(thread.info.id)}
            />
          ))}
        </div>
      </Collapse>
    </section>
  );
}
