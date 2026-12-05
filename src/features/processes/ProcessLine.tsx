import type { ProcessInfo } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { openProcess } from "./actions";
import { useLastLine } from "./output-store";
import { PortLinks } from "./PortLinks";
import { ProcessGlyph } from "./ProcessGlyph";
import { isRunning, statusText } from "./processes";
import { StopButton } from "./StopButton";

/** A background process under the call that started it: status, its latest line and ports. Opens its output. */
export function ProcessLine({ process, className }: { process: ProcessInfo; className?: string }) {
  const lastLine = useLastLine(process.id);
  const running = isRunning(process);
  return (
    <div
      role="button"
      tabIndex={0}
      title="Show output"
      onClick={() => openProcess(process)}
      onKeyDown={(e) => {
        if (e.key === "Enter") openProcess(process);
      }}
      className={cn("flex h-6 cursor-default items-center gap-2 rounded px-1.5 text-muted-foreground hover:bg-accent/50", className)}
    >
      <ProcessGlyph status={process.status} className="scale-75" />
      <span className="min-w-0 flex-1 truncate font-mono text-xs">{running ? (lastLine ?? "…") : statusText(process.status)}</span>
      <PortLinks ports={running ? process.ports : []} />
      {running && <StopButton processId={process.id} />}
    </div>
  );
}
