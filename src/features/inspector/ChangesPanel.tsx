import { GitMerge } from "lucide-react";
import { useState, type ReactNode } from "react";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import { Button } from "@/components/ui/button";
import { api } from "@/lib/api";
import type { AgentId } from "@/lib/protocol";
import { useLoad } from "@/hooks/use-load";
import { mergeThread } from "@/features/merging/actions";
import { promptKey } from "@/features/merging/merge-state";
import { useAgents } from "@/store/agents-store";
import { cn } from "@/lib/utils";
import { CommitPopover } from "./CommitPopover";
import { startPanelDrag } from "@/features/workspace/drag";
import { openPanel } from "@/features/workspace/open";
import { DiffControls } from "@/features/diffs/DiffControls";
import { DiffPane } from "@/features/diffs/DiffPane";
import type { DiffSource } from "@/features/diffs/source";
import { useDiffLayout } from "@/features/diffs/use-diff-layout";
import { useDiffVersions } from "@/features/diffs/use-diff-versions";
import { fileMenu } from "./file-menu";
import { STATUS_MARK } from "./file-status";
import { PanelMessage } from "./PanelMessage";

interface ChangesPanelProps {
  agentId: AgentId;
  title: string;
  version: number;
  /** Only what this turn changed; without it, everything since the thread started. */
  turn?: number;
  /** Rendered at the right of the header, e.g. the section toggle of the source control panel. */
  header?: ReactNode;
}

export function ChangesPanel({ agentId, title, version, turn, header }: ChangesPanelProps) {
  const merge = useAgents((s) => s.agents[agentId]?.merge ?? null);
  // What's unmerged also changes when the thread is merged or brought up to date.
  const mergeKey = merge ? promptKey(merge) : "";
  const changes = useLoad(
    turn ? `${agentId}:turn${turn}` : `${agentId}:${mergeKey}`,
    () => (turn ? api.turnChanges(agentId, turn) : api.listChanges(agentId)),
    turn ? 0 : version,
  );
  const [selected, setSelected] = useState<string | null>(null);
  const [sideBySide, toggleLayout] = useDiffLayout();

  if (changes.status === "loading") return <PanelMessage>Loading…</PanelMessage>;
  if (changes.status === "error") return <PanelMessage>{changes.error}</PanelMessage>;
  const files = changes.data;
  if (files.length === 0) {
    const none = turn ? "This turn changed no files." : merge ? "Nothing left to merge." : "No changes yet.";
    return <PanelMessage>{none}</PanelMessage>;
  }
  const source: DiffSource | undefined = turn ? { turn } : undefined;

  const path = selected && files.some((f) => f.path === selected) ? selected : files[0].path;
  const additions = files.reduce((n, f) => n + f.additions, 0);
  const deletions = files.reduce((n, f) => n + f.deletions, 0);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-2 border-b px-3 py-2">
        <span className="text-sm font-medium">
          {turn ? `Turn ${turn}: ` : ""}
          {files.length} {files.length === 1 ? "file" : "files"}
        </span>
        <span className="font-mono text-xs text-muted-foreground">
          <span className="text-status-done">+{additions}</span> <span className="text-status-failed">−{deletions}</span>
        </span>
        <span className="ml-auto flex items-center gap-1.5">
          <DiffControls sideBySide={sideBySide} onToggleLayout={toggleLayout} />
          {!turn && (
            <>
              <CommitPopover agentId={agentId} defaultMessage={title} />
              <Button size="sm" onClick={() => void mergeThread(agentId)}>
                <GitMerge className="size-3.5" />
                Merge
              </Button>
            </>
          )}
          {header}
        </span>
      </div>
      <ul className="max-h-40 shrink-0 overflow-y-auto border-b py-1">
        {files.map((f) => (
          <li key={f.path}>
            <ContextMenuFor items={() => fileMenu({ agentId, path: f.path, changed: !turn, deleted: f.status === "deleted" })}>
              <button
                type="button"
                onClick={() => setSelected(f.path)}
                onDoubleClick={() => openPanel({ kind: "diff", agentId, path: f.path, source }, { keep: true })}
                // Into the dock it opens the diff; into a chat it inserts the path.
                draggable
                onDragStart={(e) => startPanelDrag(e, { kind: "diff", agentId, path: f.path, source })}
                title="Double-click to open in its own panel"
                className={cn(
                  "flex h-7 w-full items-center gap-2 px-3 text-left font-mono text-[12.5px] hover:bg-accent/60 data-[state=open]:bg-accent/60",
                  f.path === path && "bg-accent",
                )}
              >
                <span className="w-3 text-muted-foreground">{STATUS_MARK[f.status]}</span>
                <FileName path={f.path} />
                <span className="ml-auto shrink-0 text-[11px] tabular-nums">
                  <span className="text-status-done">+{f.additions}</span>{" "}
                  <span className="text-status-failed">−{f.deletions}</span>
                </span>
              </button>
            </ContextMenuFor>
          </li>
        ))}
      </ul>
      <div className="min-h-0 flex-1">
        <FileDiff agentId={agentId} path={path} source={source} sideBySide={sideBySide} />
      </div>
    </div>
  );
}

/** File name first, directory muted after it, so long paths stay scannable. */
export function FileName({ path }: { path: string }) {
  const slash = path.lastIndexOf("/");
  return (
    <span className="flex min-w-0 items-baseline gap-2">
      <span className="shrink-0">{path.slice(slash + 1)}</span>
      {slash > 0 && <span className="truncate text-[11px] text-muted-foreground">{path.slice(0, slash)}</span>}
    </span>
  );
}

interface FileDiffProps {
  agentId: AgentId;
  path: string;
  source?: DiffSource;
  sideBySide: boolean;
}

function FileDiff({ agentId, path, source, sideBySide }: FileDiffProps) {
  return <DiffPane load={useDiffVersions(agentId, path, source)} sideBySide={sideBySide} />;
}
