import { Clock } from "lucide-react";
import type { MouseEvent } from "react";
import type { AgentStatus } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { StatusGlyph } from "@/features/agents/StatusGlyph";
import { openAgent } from "@/features/workspace/open";
import { DEPENDENCY_LABEL, type Dependency, type DependencyStatus } from "./schedule";

/** The status glyph a dependency shows; scheduled and deleted ones have their own. */
const GLYPH: Partial<Record<DependencyStatus, AgentStatus>> = {
  running: "working",
  done: "done",
  failed: "failed",
  stopped: "cancelled",
};

/** Threads a schedule waits for, with their live status; each opens its thread. */
export function DependencyList({ deps, className }: { deps: readonly Dependency[]; className?: string }) {
  const open = (e: MouseEvent, id: string) => {
    // Inside a sidebar row (through a portal), the row would open too.
    e.stopPropagation();
    openAgent(id);
  };
  return (
    <ul className={cn("flex flex-col", className)}>
      {deps.map((dep) => (
        <li key={dep.id}>
          <button
            type="button"
            disabled={dep.status === "deleted"}
            onClick={(e) => open(e, dep.id)}
            className="flex w-full min-w-0 items-center gap-2 rounded px-1.5 py-1 text-left hover:bg-accent disabled:hover:bg-transparent"
          >
            <DependencyGlyph status={dep.status} />
            <span className={cn("min-w-0 flex-1 truncate", dep.status === "deleted" && "text-muted-foreground line-through")}>
              {dep.title}
            </span>
            <span className={cn("shrink-0 text-xs", dep.status === "failed" ? "text-status-failed" : "text-muted-foreground")}>
              {DEPENDENCY_LABEL[dep.status]}
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}

function DependencyGlyph({ status }: { status: DependencyStatus }) {
  const glyph = GLYPH[status];
  if (glyph) return <StatusGlyph status={glyph} />;
  if (status === "scheduled") return <Clock className="size-3.5 shrink-0 text-muted-foreground" />;
  return <span className="size-3.5 shrink-0" />;
}
