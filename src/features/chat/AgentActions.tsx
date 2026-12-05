import { ArrowUpLeft, Ellipsis, Square, Terminal, type LucideIcon } from "lucide-react";
import { DropdownMenuFor } from "@/components/DropdownMenuFor";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import type { AgentId } from "@/lib/protocol";
import { isActive, type AgentState } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { agentMenu } from "@/features/agents/agent-menu";
import { spawnItemKey } from "@/features/agents/steps";
import { SharedWith } from "@/features/external/SharedWith";
import { openProcesses } from "@/features/processes/actions";
import { selectRunningProcessCount } from "@/features/processes/processes";
import { openAgent } from "@/features/workspace/open";
import { cn } from "@/lib/utils";
import { stopAgent } from "./actions";

/**
 * An agent's actions in its dock group's tab bar: only what's live shows as an icon (who it's
 * shared with, running processes, Stop, where it came from); the rest is in the "More" menu,
 * the same menu as right-clicking it in the threads sidebar. The title, status and numbers
 * aren't repeated here: the tab and the sidebar already show them.
 */
export function AgentActions({ agentId }: { agentId: AgentId }) {
  const agent = useAgents((s) => s.agents[agentId]);
  const parent = useAgents((s) => (agent?.info.parentId ? s.agents[agent.info.parentId] : undefined));
  const origin = useOrigin(agent, parent);
  const runningProcesses = useAgents((s) => (agent ? selectRunningProcessCount(s, agent.info.rootId) : 0));
  if (!agent) return null;

  const { id, parentId } = agent.info;
  const isThread = parentId === null;

  return (
    <span className="flex items-center">
      {isThread && <SharedWith threadId={id} projectId={agent.info.projectId} participants={agent.participants} />}
      {runningProcesses > 0 && <ProcessCount count={runningProcesses} />}
      {isActive(agent.status) && <Action icon={Square} label="Stop" filled onClick={() => void stopAgent(id)} />}
      {origin && <Action icon={ArrowUpLeft} label={origin.label} onClick={origin.open} />}
      <DropdownMenuFor items={() => agentMenu(agent, { open: false })}>
        <button
          type="button"
          aria-label="More"
          title="More"
          className="grid size-6 place-items-center rounded text-muted-foreground hover:bg-accent hover:text-foreground data-[state=open]:bg-accent data-[state=open]:text-foreground"
        >
          <Ellipsis className="size-3.5" />
        </button>
      </DropdownMenuFor>
    </span>
  );
}

/** How many processes the thread has running, quietly; opens the Processes panel. */
function ProcessCount({ count }: { count: number }) {
  const label = count === 1 ? "1 process running" : `${count} processes running`;
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          aria-label={label}
          onClick={() => openProcesses()}
          className="flex h-6 items-center gap-1 rounded px-1.5 text-muted-foreground hover:bg-accent hover:text-foreground"
        >
          <Terminal className="size-3.5" />
          <span className="font-mono text-[11px] tabular-nums">{count}</span>
        </button>
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  );
}

interface ActionProps {
  icon: LucideIcon;
  label: string;
  onClick: () => void;
  filled?: boolean;
}

function Action({ icon: Icon, label, onClick, filled }: ActionProps) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          aria-label={label}
          onClick={onClick}
          className="grid size-6 place-items-center rounded text-muted-foreground hover:bg-accent hover:text-foreground"
        >
          <Icon className={cn("size-3.5", filled && "size-2.5 fill-current")} />
        </button>
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  );
}

/** Where this agent came from, as a jump: the fork source, or the spot in the parent that started it. */
function useOrigin(agent: AgentState | undefined, parent: AgentState | undefined): { label: string; open: () => void } | null {
  const from = agent?.info.forkedFrom;
  const sourceTitle = useAgents((s) => (from ? s.agents[from.agentId]?.info.title : undefined));
  if (!agent) return null;
  if (from) {
    return { label: `Forked from ${sourceTitle ?? "a thread"} · turn ${from.turn}`, open: () => openAgent(from.agentId) };
  }
  const itemKey = parent ? spawnItemKey(parent, agent.info.id) : null;
  if (!parent || !itemKey) return null;
  return { label: `Back to ${parent.info.title}`, open: () => openAgent(parent.info.id, { itemKey }) };
}
