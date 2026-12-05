import { KeyRound, TriangleAlert } from "lucide-react";
import type { McpServerDetail } from "@/lib/protocol";
import { effectOf, sentValues, type McpEntry } from "./server";

interface ServerSummaryProps {
  entry: McpEntry;
  /** The engine's account of each header and env entry, naming what it sends where; used when given. */
  details?: readonly McpServerDetail[];
}

/** What a server will run or connect to, and every env var or header it gets, with secrets marked. */
export function ServerSummary({ entry, details }: ServerSummaryProps) {
  const effect = effectOf(entry);
  const values = sentValues(entry);
  return (
    <div className="flex min-w-0 flex-col gap-1 text-sm">
      <p className="text-muted-foreground">
        {effect.kind === "runs" ? (
          <>
            Runs <code className="selectable font-mono text-xs break-all text-foreground">{effect.commandLine}</code> on your computer
          </>
        ) : (
          <>
            Connects to <span className="text-foreground">{effect.host}</span>
          </>
        )}
      </p>
      {details
        ? details.map((d) => (
            <p key={d.text} className="flex min-w-0 items-center gap-1.5 font-mono text-xs text-muted-foreground">
              {d.warning && <TriangleAlert className="size-3 shrink-0 text-foreground" aria-label="Sends one of Muon's keys" />}
              <span className="selectable break-all">{d.text}</span>
            </p>
          ))
        : values.map((v) => (
            <p key={v.key} className="flex min-w-0 items-center gap-1.5 font-mono text-xs text-muted-foreground">
              {v.secrets.length > 0 && <KeyRound className="size-3 shrink-0" aria-label="Secret" />}
              <span className="selectable break-all">
                {v.label} {v.key}: {v.value}
              </span>
            </p>
          ))}
    </div>
  );
}
