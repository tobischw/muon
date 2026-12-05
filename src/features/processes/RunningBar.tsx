import { SquareTerminal } from "lucide-react";
import { useMemo } from "react";
import { COLUMN, COLUMN_INSET } from "@/features/chat/column";
import type { AgentId, ProcessInfo } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { useNow } from "@/hooks/use-now";
import { useAgents } from "@/store/agents-store";
import { openProcess } from "./actions";
import { LONG_RUNNING_MS, pinnedProcesses } from "./announce-rules";
import { PortLinks } from "./PortLinks";
import { shortCommand } from "./processes";
import { Runtime } from "./Runtime";
import { StopButton } from "./StopButton";

/**
 * The thread's long-running processes, pinned above its chat while they run: servers and
 * watchers at once, other commands once they've run a while. Click one for its live terminal.
 */
export function RunningBar({ threadId }: { threadId: AgentId }) {
  const all = useAgents((s) => s.processes);
  const running = useMemo(
    () => Object.values(all).filter((p) => p.threadId === threadId && p.status.state === "running"),
    [all, threadId],
  );
  // Tick only while a foreground command could still cross the long-running mark.
  const now = useNow(running.some((p) => !p.background), LONG_RUNNING_MS / 4);
  const shown = pinnedProcesses(running, now);
  if (shown.length === 0) return null;
  return (
    <div className="border-b py-1.5">
      <div className={COLUMN}>
        <ul className={cn(COLUMN_INSET, "flex flex-col gap-0.5")}>
          {shown.map((p) => (
            <ProcessRow key={p.id} process={p} />
          ))}
        </ul>
      </div>
    </div>
  );
}

function ProcessRow({ process }: { process: ProcessInfo }) {
  return (
    <li className="flex h-7 items-center gap-2 text-sm">
      <span aria-hidden className="size-1.5 shrink-0 animate-pulse-dot rounded-full bg-status-working" />
      <button
        type="button"
        onClick={() => openProcess(process, { keep: true })}
        title="Open its live terminal"
        className="flex min-w-0 flex-1 items-center gap-2 text-left hover:text-foreground"
      >
        <span className="min-w-0 truncate font-mono text-[12.5px]">{shortCommand(process.command, 80)}</span>
        <SquareTerminal className="size-3.5 shrink-0 text-muted-foreground" />
      </button>
      <PortLinks ports={process.ports} className="text-xs" />
      <Runtime process={process} className="text-xs text-muted-foreground" />
      <StopButton processId={process.id} />
    </li>
  );
}
