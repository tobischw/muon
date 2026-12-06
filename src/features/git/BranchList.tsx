import { useState, type RefObject } from "react";
import { ChevronRight } from "lucide-react";
import { RelativeTime } from "@/components/RelativeTime";
import { Highlighted } from "@/components/search/Highlighted";
import { stepRowFocus } from "@/components/search/list-focus";
import { StatusGlyph } from "@/features/agents/StatusGlyph";
import { openAgent } from "@/features/workspace/open";
import type { GitBranch, GitBranchKind } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { useAgents } from "@/store/agents-store";
import { aheadBehindLabel, BRANCH_ROW, type BranchGroup } from "./branches";

interface BranchListProps {
  groups: BranchGroup[];
  defaultBranch: string | null;
  query: string;
  onSelect: (name: string) => void;
  listRef: RefObject<HTMLDivElement | null>;
  /** ↑ from the first row: back to the search field. */
  onAboveFirst: () => void;
}

/** Threads', local and remote branches, each group foldable. */
export function BranchList({ groups, defaultBranch, query, onSelect, listRef, onAboveFirst }: BranchListProps) {
  const [folded, setFolded] = useState<ReadonlySet<GitBranchKind>>(new Set());
  if (groups.length === 0) {
    return <p className="px-3 py-6 text-center text-sm text-muted-foreground">{query ? "No matches" : "No branches yet."}</p>;
  }
  const toggle = (kind: GitBranchKind) =>
    setFolded((prev) => {
      const next = new Set(prev);
      if (!next.delete(kind)) next.add(kind);
      return next;
    });

  return (
    <div ref={listRef} className="min-h-0 flex-1 overflow-y-auto pb-2" onKeyDown={(e) => stepRowFocus(e, BRANCH_ROW, onAboveFirst)}>
      {groups.map((group) => {
        // Searching shows every match, folded or not.
        const open = query !== "" || !folded.has(group.kind);
        return (
          <section key={group.kind}>
            <button
              type="button"
              aria-expanded={open}
              onClick={() => toggle(group.kind)}
              className="flex w-full items-center gap-1 px-3 pt-3 pb-1 text-xs text-muted-foreground hover:text-foreground"
            >
              <ChevronRight className={cn("size-3 transition-transform", open && "rotate-90")} />
              {group.title}
              <span className="tabular-nums">{group.branches.length}</span>
            </button>
            {open && (
              <ul>
                {group.branches.map((branch) => (
                  <li key={branch.name}>
                    <BranchRow branch={branch} defaultBranch={defaultBranch} query={query} onSelect={onSelect} />
                  </li>
                ))}
              </ul>
            )}
          </section>
        );
      })}
    </div>
  );
}

interface BranchRowProps {
  branch: GitBranch;
  defaultBranch: string | null;
  query: string;
  onSelect: (name: string) => void;
}

/** Its name (a thread's title, for a thread's branch), how it stands against the default branch, and its last commit. */
function BranchRow({ branch, defaultBranch, query, onSelect }: BranchRowProps) {
  const thread = useAgents((s) => (branch.threadId ? s.agents[branch.threadId] : undefined));
  const standing = aheadBehindLabel(branch, defaultBranch);
  return (
    <button
      type="button"
      data-branch-row
      onClick={() => onSelect(branch.name)}
      onDoubleClick={thread ? () => openAgent(thread.info.id, { keep: true }) : undefined}
      title={thread ? `${branch.name}\nDouble-click to open the thread` : branch.name}
      className="flex w-full flex-col gap-0.5 px-3 py-1.5 text-left hover:bg-accent/60 focus-visible:bg-accent focus-visible:outline-none"
    >
      <span className="flex w-full min-w-0 items-center gap-2">
        {thread && <StatusGlyph status={thread.status} />}
        <span className={cn("min-w-0 flex-1 truncate", thread ? "text-sm" : "font-mono text-[12.5px]")}>
          <Highlighted text={thread ? thread.info.title : branch.name} query={query} />
        </span>
        {standing?.text && (
          <span className="shrink-0 font-mono text-[11px] text-muted-foreground tabular-nums" title={standing.title}>
            {standing.text}
          </span>
        )}
      </span>
      <span className="flex w-full min-w-0 items-center gap-2 text-xs text-muted-foreground">
        <span className="min-w-0 flex-1 truncate">
          <Highlighted text={branch.head.subject} query={query} />
        </span>
        <RelativeTime at={branch.head.at} className="shrink-0 tabular-nums" />
      </span>
    </button>
  );
}
