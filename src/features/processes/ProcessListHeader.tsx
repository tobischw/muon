import type { RefObject } from "react";
import { ListFilter, SquareTerminal } from "lucide-react";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { SearchField } from "@/components/search/SearchField";
import { SEARCH_FIELD_BUTTON } from "@/components/search/styles";
import { Segmented } from "@/components/Segmented";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import type { AgentId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { agentColor } from "@/features/agents/status";
import { useAgents } from "@/store/agents-store";
import { isNarrowed, STATUS_FILTER_LABEL, type ProcessFilter, type StatusFilter } from "./process-filter";

export type Scope = "thread" | "project";
const SCOPE_LABELS: Record<Scope, string> = { thread: "Thread", project: "Project" };

/** The agent menu's value for "every agent"; radio values are strings. */
const ANY_AGENT = "";

interface ProcessListHeaderProps {
  filter: ProcessFilter;
  onFilter: (filter: ProcessFilter) => void;
  counts: Record<StatusFilter, number>;
  /** Agents to filter by; the agent section shows only when there's a choice. */
  agents: readonly AgentId[];
  /** Thread or project; absent when there's no thread to narrow to. */
  scope?: { value: Scope; onChange: (scope: Scope) => void };
  inputRef: RefObject<HTMLInputElement | null>;
  /** Arrow down from the field moves into the list. */
  onArrowDown: () => void;
  /** Processes shown, while searching or filtering. */
  count: number | null;
  /** Absent where you may not open a terminal. */
  onNewTerminal?: () => void;
}

/** One line above the processes: search, the filter menu, a new terminal, and the Thread/Project switch. */
export function ProcessListHeader({ filter, onFilter, counts, agents, scope, inputRef, onArrowDown, count, onNewTerminal }: ProcessListHeaderProps) {
  return (
    <div className="flex items-center gap-2 px-2 pt-2 pb-1">
      <SearchField
        value={filter.query}
        onChange={(query) => onFilter({ ...filter, query })}
        label="Search processes"
        inputRef={inputRef}
        onArrowDown={onArrowDown}
        count={count}
        trailing={<FilterMenu filter={filter} onFilter={onFilter} counts={counts} agents={agents} />}
        className="flex-1"
      />
      {onNewTerminal && (
        <Tooltip>
          <TooltipTrigger asChild>
            <button
              type="button"
              aria-label="New terminal"
              onClick={onNewTerminal}
              className="grid size-7 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground"
            >
              <SquareTerminal className="size-4" />
            </button>
          </TooltipTrigger>
          <TooltipContent>New terminal (⌃`)</TooltipContent>
        </Tooltip>
      )}
      {scope && <Segmented options={SCOPE_LABELS} value={scope.value} onChange={scope.onChange} />}
    </div>
  );
}

function FilterMenu({ filter, onFilter, counts, agents }: Pick<ProcessListHeaderProps, "filter" | "onFilter" | "counts" | "agents">) {
  const narrowed = isNarrowed(filter);
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        aria-label="Filter processes"
        title="Filter"
        className={cn(SEARCH_FIELD_BUTTON, narrowed && "text-foreground")}
      >
        <ListFilter className="size-3.5" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-52">
        <DropdownMenuLabel className="text-xs font-normal text-muted-foreground">Status</DropdownMenuLabel>
        <DropdownMenuRadioGroup value={filter.status} onValueChange={(v) => onFilter({ ...filter, status: v as StatusFilter })}>
          {(Object.keys(STATUS_FILTER_LABEL) as StatusFilter[]).map((status) => (
            <DropdownMenuRadioItem key={status} value={status}>
              <span className="flex-1">{STATUS_FILTER_LABEL[status]}</span>
              <span className="text-xs text-muted-foreground tabular-nums">{counts[status]}</span>
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
        {agents.length > 1 && (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuLabel className="text-xs font-normal text-muted-foreground">Agent</DropdownMenuLabel>
            <DropdownMenuRadioGroup
              value={filter.agentId ?? ANY_AGENT}
              onValueChange={(v) => onFilter({ ...filter, agentId: v === ANY_AGENT ? null : v })}
            >
              <DropdownMenuRadioItem value={ANY_AGENT}>Any agent</DropdownMenuRadioItem>
              {agents.map((agentId) => (
                <AgentItem key={agentId} agentId={agentId} />
              ))}
            </DropdownMenuRadioGroup>
          </>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function AgentItem({ agentId }: { agentId: AgentId }) {
  const agent = useAgents((s) => s.agents[agentId]?.info);
  return (
    <DropdownMenuRadioItem value={agentId}>
      {agent && <span className="size-1.5 shrink-0 rounded-full" style={{ background: agentColor(agent.color) }} />}
      <span className="min-w-0 flex-1 truncate">{agent?.title ?? "Agent"}</span>
    </DropdownMenuRadioItem>
  );
}
