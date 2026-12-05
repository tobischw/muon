import { Archive, ArrowUpLeft, GitFork, Pin, Square, Terminal, type LucideIcon } from "lucide-react";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import type { AgentId } from "@/lib/protocol";
import { isActive, latestCheckpointTurn, type AgentState } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { spawnItemKey } from "@/features/agents/steps";
import { SharedWith } from "@/features/external/SharedWith";
import { openProcesses } from "@/features/processes/actions";
import { selectRunningProcessCount } from "@/features/processes/processes";
import { openAgent } from "@/features/workspace/open";
import { cn } from "@/lib/utils";
import { archiveThread, forkAt, pinThread, stopAgent } from "./actions";

/**
 * An agent's actions as small icons, shown in its dock group's tab bar. The title, status and
 * numbers aren't repeated here: the tab and the threads sidebar already show them.
 */
export function AgentActions({ agentId }: { agentId: AgentId }) {
  const agent = useAgents((s) => s.agents[agentId]);
  const parent = useAgents((s) => (agent?.info.parentId ? s.agents[agent.info.parentId] : undefined));
  const origin = useOrigin(agent, parent);
  const runningProcesses = useAgents((s) => (agent ? selectRunningProcessCount(s, agent.info.rootId) : 0));
  if (!agent) return null;

  const { id, kind, parentId } = agent.info;
  const isThread = parentId === null;
  const forkTurn = kind === "subagent" ? null : latestCheckpointTurn(agent);

  return (
    <span className="flex items-center">
      {isThread && <SharedWith threadId={id} projectId={agent.info.projectId} participants={agent.participants} />}
      {runningProcesses > 0 && <ProcessCount count={runningProcesses} />}
      {isActive(agent.status) && <Action icon={Square} label="Stop" filled onClick={() => void stopAgent(id)} />}
      {origin && <Action icon={ArrowUpLeft} label={origin.label} onClick={origin.open} />}
      {forkTurn !== null && <Action icon={GitFork} label={`Fork from turn ${forkTurn}`} onClick={() => void forkAt(id, forkTurn)} />}
      {isThread && (
        <Action
          icon={Pin}
          label={agent.pinned ? "Unpin" : "Pin to top"}
          pressed={agent.pinned}
          onClick={() => void pinThread(id, !agent.pinned)}
        />
      )}
      {/* Reopening lives in the Done banner above the transcript. */}
      {isThread && !agent.archived && <Action icon={Archive} label="Move to Done" onClick={() => void archiveThread(id, true)} />}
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
  pressed?: boolean;
  filled?: boolean;
}

function Action({ icon: Icon, label, onClick, pressed, filled }: ActionProps) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          aria-label={label}
          aria-pressed={pressed}
          onClick={onClick}
          className={cn(
            "grid size-6 place-items-center rounded text-muted-foreground hover:bg-accent hover:text-foreground",
            pressed && "text-foreground",
          )}
        >
          <Icon className={cn("size-3.5", (filled || pressed) && "fill-current", filled && "size-2.5")} />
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
