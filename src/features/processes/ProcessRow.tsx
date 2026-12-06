import { Highlighted } from "@/components/search/Highlighted";
import type { ProcessInfo } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { agentColor } from "@/features/agents/status";
import { ROW_FOCUS } from "@/features/agents/tree";
import { useAgents } from "@/store/agents-store";
import { openProcess } from "./actions";
import { PortLinks } from "./PortLinks";
import { ProcessGlyph } from "./ProcessGlyph";
import { isRunning, processState, shortCommand, statusText } from "./processes";
import { Runtime } from "./Runtime";
import { StopButton } from "./StopButton";

/**
 * One process: its command, ports and a stop button (or how it ended), and below, the agent that
 * ran it and for how long. Click previews its output; double-click or Enter keeps it open.
 */
export function ProcessRow({ process, query = "" }: { process: ProcessInfo; query?: string }) {
  const agent = useAgents((s) => s.agents[process.agentId]?.info);
  const running = isRunning(process);
  const state = processState(process.status);
  return (
    <div
      role="button"
      tabIndex={0}
      data-process-row=""
      title={process.command}
      onClick={() => openProcess(process)}
      onDoubleClick={() => openProcess(process, { keep: true })}
      onKeyDown={(e) => {
        if (e.key === "Enter") openProcess(process, { keep: true });
      }}
      className={cn("flex cursor-default flex-col gap-0.5 px-2 py-1.5 hover:bg-foreground/[0.03]", ROW_FOCUS)}
    >
      <div className="flex h-5 items-center gap-2.5">
        <ProcessGlyph status={process.status} />
        <span className={cn("min-w-0 flex-1 truncate font-mono text-[13px]", !running && "text-muted-foreground")}>
          <Highlighted text={shortCommand(process.command, 200)} query={query} />
        </span>
        {running ? (
          <>
            <PortLinks ports={process.ports} />
            <StopButton processId={process.id} />
          </>
        ) : (
          state !== "ok" && (
            <span className={cn("shrink-0 text-xs", state === "failed" ? "text-status-failed" : "text-muted-foreground")}>
              {statusText(process.status)}
            </span>
          )
        )}
      </div>
      <div className="flex items-center gap-2 pl-6 text-xs text-muted-foreground">
        {agent && <span className="size-1.5 shrink-0 rounded-full" style={{ background: agentColor(agent.color) }} />}
        <span className="min-w-0 flex-1 truncate">
          <Highlighted text={agent?.title ?? "Agent"} query={query} />
        </span>
        <Runtime process={process} />
      </div>
    </div>
  );
}
