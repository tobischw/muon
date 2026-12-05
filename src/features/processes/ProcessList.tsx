import { useState } from "react";
import { useShallow } from "zustand/react/shallow";
import type { AgentId, ProcessInfo, ProjectId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { agentColor } from "@/features/agents/status";
import { Segmented } from "@/features/preview/Segmented";
import { useAgents } from "@/store/agents-store";
import { openProcess } from "./actions";
import { PortLinks } from "./PortLinks";
import { ProcessGlyph } from "./ProcessGlyph";
import { isRunning, selectProcesses } from "./processes";
import { Runtime } from "./Runtime";
import { StopButton } from "./StopButton";

type Scope = "thread" | "project";
const SCOPE_LABELS: Record<Scope, string> = { thread: "Thread", project: "Project" };

/** The processes of a thread (switchable to its whole project), running first. Fills its container. */
export function ProcessList({ threadId, projectId }: { threadId: AgentId | null; projectId: ProjectId | null }) {
  const [scope, setScope] = useState<Scope>("thread");
  const byThread = threadId !== null && scope === "thread";
  const processes = useAgents(useShallow((s) => selectProcesses(s, byThread ? { threadId } : { projectId })));

  return (
    <div className="flex h-full flex-col">
      {threadId && (
        <div className="flex justify-end px-3 pt-2">
          <Segmented options={SCOPE_LABELS} value={scope} onChange={setScope} />
        </div>
      )}
      <div className="min-h-0 flex-1 overflow-y-auto p-2">
        {processes.length === 0 ? (
          <p className="p-2 text-sm text-muted-foreground">No processes yet.</p>
        ) : (
          <ul className="flex flex-col">
            {processes.map((process) => (
              <li key={process.id}>
                <ProcessRow process={process} />
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}

function ProcessRow({ process }: { process: ProcessInfo }) {
  const agent = useAgents((s) => s.agents[process.agentId]?.info);
  const running = isRunning(process);
  return (
    <div
      role="button"
      tabIndex={0}
      title={process.command}
      onClick={() => openProcess(process)}
      onDoubleClick={() => openProcess(process, { keep: true })}
      onKeyDown={(e) => {
        if (e.key === "Enter") openProcess(process, { keep: true });
      }}
      className="group flex cursor-default flex-col gap-0.5 rounded-md px-2 py-1.5 hover:bg-accent/50"
    >
      <div className="flex items-center gap-2.5">
        <ProcessGlyph status={process.status} />
        <span className={cn("min-w-0 flex-1 truncate font-mono text-[13px]", !running && "text-muted-foreground")}>
          {process.command}
        </span>
        <PortLinks ports={running ? process.ports : []} />
        {running && <StopButton processId={process.id} />}
      </div>
      <div className="flex items-center gap-2 pl-6 text-xs text-muted-foreground">
        {agent && <span className="size-1.5 shrink-0 rounded-full" style={{ background: agentColor(agent.color) }} />}
        <span className="min-w-0 flex-1 truncate">{agent?.title ?? "Agent"}</span>
        <Runtime process={process} />
      </div>
    </div>
  );
}
