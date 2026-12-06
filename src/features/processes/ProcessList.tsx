import { useMemo, useRef, useState, type KeyboardEvent } from "react";
import { ChevronRight } from "lucide-react";
import { useShallow } from "zustand/react/shallow";
import { Collapse } from "@/components/Collapse";
import type { AgentId, ProcessInfo, ProjectId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { ROW_FOCUS } from "@/features/agents/tree";
import { useAgents } from "@/store/agents-store";
import { useProcessList } from "./list-store";
import { finishedForcedOpen, groupProcesses, listNotice, NO_FILTER, processAgents, type ProcessFilter } from "./process-filter";
import { selectScopedProcesses } from "./processes";
import { ProcessListHeader, type Scope } from "./ProcessListHeader";
import { ProcessRow } from "./ProcessRow";

const ROW = "[data-process-row]";

interface ProcessListProps {
  /** Which panel this is, to remember its Finished group open or closed. */
  listId: string;
  threadId: AgentId | null;
  projectId: ProjectId | null;
}

/**
 * The processes of a thread (switchable to its whole project): running ones on top, finished ones
 * in a group below that stays closed until opened, searched or filtered for. Fills its container.
 */
export function ProcessList({ listId, threadId, projectId }: ProcessListProps) {
  const [scope, setScope] = useState<Scope>("thread");
  const [filter, setFilter] = useState<ProcessFilter>(NO_FILTER);
  const byThread = threadId !== null && scope === "thread";
  const processes = useAgents(useShallow((s) => selectScopedProcesses(s, byThread ? { threadId } : { projectId })));
  const agents = useAgents((s) => s.agents);
  const groups = useMemo(
    () => groupProcesses(processes, filter, (id) => agents[id]?.info.title),
    [processes, filter, agents],
  );
  const agentIds = useMemo(() => processAgents(processes), [processes]);
  const notice = listNotice(processes.length, groups, filter);

  const searchRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);

  // Arrow keys step through the rows (and the Finished toggle); up from the first returns to search.
  const onListKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    const rows = [...e.currentTarget.querySelectorAll<HTMLElement>(ROW)].filter((row) => !row.closest("[inert]"));
    const at = rows.indexOf(document.activeElement as HTMLElement);
    if (at < 0) return;
    e.preventDefault();
    const next = at + (e.key === "ArrowDown" ? 1 : -1);
    if (next < 0) searchRef.current?.focus();
    else rows[Math.min(next, rows.length - 1)].focus();
  };

  return (
    <div className="flex h-full flex-col">
      <ProcessListHeader
        filter={filter}
        onFilter={setFilter}
        counts={groups.counts}
        agents={agentIds}
        scope={
          threadId
            ? {
                value: scope,
                onChange: (next) => {
                  setScope(next);
                  setFilter((f) => ({ ...f, agentId: null }));
                },
              }
            : undefined
        }
        inputRef={searchRef}
        onArrowDown={() => listRef.current?.querySelector<HTMLElement>(ROW)?.focus()}
      />
      <div ref={listRef} onKeyDown={onListKeyDown} className="min-h-0 flex-1 overflow-y-auto px-2 pb-2">
        {notice && <p className="px-2 py-1.5 text-sm text-muted-foreground">{notice}</p>}
        <Rows processes={groups.running} />
        {groups.finished.length > 0 && (
          <FinishedGroup listId={listId} processes={groups.finished} forceOpen={finishedForcedOpen(filter)} />
        )}
      </div>
    </div>
  );
}

function Rows({ processes }: { processes: readonly ProcessInfo[] }) {
  if (processes.length === 0) return null;
  return (
    <ul className="flex flex-col">
      {processes.map((process) => (
        <li key={process.id}>
          <ProcessRow process={process} />
        </li>
      ))}
    </ul>
  );
}

/** Finished processes, folded away like Done in the threads sidebar; open while searching or filtering for them. */
function FinishedGroup({ listId, processes, forceOpen }: { listId: string; processes: readonly ProcessInfo[]; forceOpen: boolean }) {
  const storedOpen = useProcessList((s) => s.finishedOpen[listId] === true);
  const setOpen = useProcessList((s) => s.setFinishedOpen);
  const open = forceOpen || storedOpen;
  return (
    <div className="mt-1 flex flex-col">
      <button
        type="button"
        data-process-row=""
        aria-expanded={open}
        onClick={() => !forceOpen && setOpen(listId, !storedOpen)}
        className={cn("flex items-center gap-2.5 px-2 py-1.5 text-left hover:bg-foreground/[0.03]", ROW_FOCUS)}
      >
        <ChevronRight className={cn("size-3.5 shrink-0 text-muted-foreground transition-transform", open && "rotate-90")} />
        <span className="text-sm text-muted-foreground">Finished</span>
        <span className="text-xs text-muted-foreground tabular-nums">{processes.length}</span>
      </button>
      <Collapse open={open}>
        <Rows processes={processes} />
      </Collapse>
    </div>
  );
}
