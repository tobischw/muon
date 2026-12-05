import { Square } from "lucide-react";
import type { ProcessId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { stopProcess } from "./actions";

export function StopButton({ processId, className }: { processId: ProcessId; className?: string }) {
  return (
    <button
      type="button"
      aria-label="Stop"
      title="Stop"
      onClick={(e) => {
        e.stopPropagation();
        stopProcess(processId);
      }}
      className={cn("grid size-5 shrink-0 place-items-center rounded text-muted-foreground hover:bg-accent hover:text-foreground", className)}
    >
      <Square className="size-2.5 fill-current" />
    </button>
  );
}
