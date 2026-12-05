import { KeyRound } from "lucide-react";
import { effectOf, sentValues, type McpEntry } from "./server";

/** What a server will run or connect to, and every env var or header it gets, with secrets marked. */
export function ServerSummary({ entry }: { entry: McpEntry }) {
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
      {values.map((v) => (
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
