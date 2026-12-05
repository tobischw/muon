import type { McpServerStatus } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { ApprovalButtons, ToneDot } from "./ApprovalButtons";
import { approvalDetails, serverDecision, serverStateLabel, serverTone } from "./tools-and-hooks";

interface McpServerRowProps {
  server: McpServerStatus;
  /** Where it comes from, e.g. "Project" or the extension's name. */
  source?: string;
  /** Approves or denies a project server; extension servers have nothing to decide. */
  onDecide?: (approved: boolean) => void;
}

/** One MCP server: its state, the exact command or URL it runs, what it sends, and why it failed. */
export function McpServerRow({ server, source, onDecide }: McpServerRowProps) {
  const { state } = server;
  const decision = serverDecision(server);
  return (
    <li className="flex flex-col gap-0.5 text-sm">
      <div className="flex min-h-6 items-center gap-2">
        <ToneDot tone={serverTone(state)} />
        <span className="font-medium">{server.name}</span>
        <span className="min-w-0 flex-1 truncate text-xs text-muted-foreground">
          {serverStateLabel(state)}
          {source && ` · ${source}`}
        </span>
        {onDecide && decision && <ApprovalButtons decision={decision} onDecide={onDecide} />}
      </div>
      <code className="selectable pl-4 font-mono text-xs break-all text-muted-foreground">{server.target}</code>
      {approvalDetails(server).map((detail) => (
        <code key={detail.text} className={cn("selectable pl-4 font-mono text-xs break-all", detail.warning ? "text-destructive" : "text-muted-foreground")}>
          {detail.text}
        </code>
      ))}
      {(state.kind === "invalid" || state.kind === "failed") && <p className="selectable pl-4 text-xs break-words">{state.message}</p>}
      {state.kind === "failed" && state.stderr && (
        <details className="pl-4">
          <summary className="cursor-default text-xs text-muted-foreground">Output</summary>
          <pre className="selectable mt-1 max-h-40 overflow-auto font-mono text-xs whitespace-pre-wrap text-muted-foreground">{state.stderr}</pre>
        </details>
      )}
      {state.kind === "running" && state.tools.length > 0 && (
        <p className="pl-4 text-xs break-words text-muted-foreground">{state.tools.join(", ")}</p>
      )}
    </li>
  );
}
