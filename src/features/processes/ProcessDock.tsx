import { SquareTerminal } from "lucide-react";
import { useMemo } from "react";
import { StackCard } from "@/features/chat/StackCard";
import { useNow } from "@/hooks/use-now";
import type { AgentId, ProcessInfo } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { openProcess } from "./actions";
import { dockedProcesses, LONG_RUNNING_MS } from "./announce-rules";
import { dockPorts, dockSummary } from "./dock";
import { useProcessDock } from "./dock-store";
import { PortLinks } from "./PortLinks";
import { ProcessGlyph, ProcessMark } from "./ProcessGlyph";
import { processLabel } from "./processes";
import { Runtime } from "./Runtime";
import { StopButton } from "./StopButton";

const RUNNING = { state: "running" } as const;

/**
 * The thread's long-running processes, docked above its composer while they run: servers,
 * watchers and the user's terminals at once, other commands once they've run a while. Closed, it's one line; open, a row
 * per process. Click one for its live terminal.
 */
export function ProcessDock({ threadId }: { threadId: AgentId }) {
  const all = useAgents((s) => s.processes);
  const running = useMemo(
    () => Object.values(all).filter((p) => p.threadId === threadId && p.status.state === "running"),
    [all, threadId],
  );
  // Tick only while a foreground command could still cross the long-running mark.
  const now = useNow(running.some((p) => !p.background), LONG_RUNNING_MS / 4);
  const shown = dockedProcesses(running, now);
  const open = useProcessDock((s) => s.open);
  const setOpen = useProcessDock((s) => s.setOpen);
  if (shown.length === 0) return null;
  const summary = dockSummary(shown);

  return (
    <StackCard
      label="Processes"
      open={open}
      onOpenChange={setOpen}
      summary={
        <>
          <ProcessGlyph status={RUNNING} />
          {summary.kind === "one" ? (
            <span className="min-w-0 truncate font-mono text-[12.5px]">{summary.command}</span>
          ) : (
            <span className="min-w-0 truncate">
              {summary.count}
              <span className="text-muted-foreground">
                {" · "}
                <span className="font-mono text-[12.5px]">{summary.commands}</span>
              </span>
            </span>
          )}
        </>
      }
      actions={
        !open && (
          <span className="flex shrink-0 items-center gap-2 pr-4">
            <PortLinks ports={dockPorts(shown)} host />
            {shown.length === 1 && <Runtime process={shown[0]} className="text-xs text-muted-foreground" />}
          </span>
        )
      }
    >
      <ul aria-label="Running processes" className="max-h-[40vh] overflow-y-auto px-1 pb-1">
        {shown.map((p) => (
          <ProcessRow key={p.id} process={p} />
        ))}
      </ul>
    </StackCard>
  );
}

function ProcessRow({ process }: { process: ProcessInfo }) {
  return (
    <li className="group flex h-8 items-center gap-2 rounded-md px-2 text-sm hover:bg-accent/50">
      <button
        type="button"
        onClick={() => openProcess(process, { keep: true })}
        title="Open its live terminal"
        className="flex h-full min-w-0 flex-1 items-center gap-2.5 rounded-sm text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <ProcessMark process={process} />
        <span className="min-w-0 truncate font-mono text-[12.5px]">{processLabel(process, 80)}</span>
        <SquareTerminal className="size-3.5 shrink-0 text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100" />
      </button>
      <PortLinks ports={process.ports} host />
      <Runtime process={process} className="text-xs text-muted-foreground" />
      <StopButton processId={process.id} />
    </li>
  );
}
