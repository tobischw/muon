import { GitCompare, GitFork } from "lucide-react";
import { openPanel } from "@/features/workspace/open";
import { forkAt } from "../actions";

const ACTION =
  "flex items-center gap-1 rounded px-1.5 py-0.5 opacity-60 group-hover:opacity-100 hover:bg-accent hover:text-foreground";

export function CheckpointDivider({ agentId, turn, sha }: { agentId: string; turn: number; sha: string }) {
  return (
    <div className="group flex items-center gap-3 text-xs text-muted-foreground">
      <span className="h-px flex-1 border-t border-dashed" />
      <span className="font-mono" title={sha}>
        Checkpoint {turn}
      </span>
      <button
        type="button"
        title="View changes in this turn"
        onClick={() => openPanel({ kind: "sourceControl", rootId: agentId, turn })}
        className={ACTION}
      >
        <GitCompare className="size-3" />
        Changes
      </button>
      <button type="button" onClick={() => void forkAt(agentId, turn)} className={ACTION}>
        <GitFork className="size-3" />
        Fork
      </button>
      <span className="h-px flex-1 border-t border-dashed" />
    </div>
  );
}
