import { useMemo } from "react";
import { ChevronRight, FolderCheck } from "lucide-react";
import { useShallow } from "zustand/react/shallow";
import type { AgentId, ProjectId, ThreadFolder } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { selectDoneThreads, type AgentState } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { AgentBranch } from "./AgentBranch";
import { useDone } from "./done-store";
import { FOLDER_ICON_Y, FOLDER_NAME, ROW_FOCUS, rowSurface, TOP_GLYPH_Y } from "./tree";
import { ParentStem, TreeChild } from "./TreeGuide";
import { sortThreads, type ThreadSort } from "./thread-sort";
import { useFolderDrop } from "./use-folder-drop";

interface DoneSectionProps {
  projectId: ProjectId | null;
  /** The project's folders, for the drop rules. */
  folders: readonly ThreadFolder[];
  sort: ThreadSort;
  /** Filtered Done threads when searching; overrides the project's full Done list. */
  threadsOverride?: readonly AgentState[];
  /** Always expanded while searching so Done matches are visible right away. */
  forceOpen?: boolean;
  matchHints?: ReadonlyMap<AgentId, string | null>;
}

/**
 * Done, as a folder at the end of the tree: threads dropped on it move to Done, and threads
 * dragged out of it reopen where they land. Unlike other folders it can't be renamed, moved or
 * deleted, and it's there even when empty, so there's always somewhere to drop a finished thread.
 */
export function DoneSection({ projectId, folders, sort, threadsOverride, forceOpen = false, matchHints }: DoneSectionProps) {
  const allDone = useAgents(useShallow((s) => selectDoneThreads(s, projectId).filter((t) => t.info.kind !== "context")));
  const agents = useAgents((s) => s.agents);
  const storedOpen = useDone((s) => s.sectionOpen);
  const setOpen = useDone((s) => s.setSectionOpen);
  const drop = useFolderDrop(projectId, folders, () => ({ kind: "done" }));
  const threads = useMemo(
    () => sortThreads(threadsOverride ?? allDone, sort, agents, { done: true }),
    [threadsOverride, allDone, sort, agents],
  );
  const open = forceOpen || storedOpen;
  // While searching, Done shows only when it holds matches.
  if (threadsOverride && threads.length === 0) return null;

  return (
    <div {...drop.handlers} className={cn("flex flex-col gap-px rounded-lg", drop.over && "bg-foreground/[0.06]")}>
      <div className={cn("group relative flex items-center", rowSurface(false))}>
        {open && threads.length > 0 && <ParentStem level={0} glyphY={FOLDER_ICON_Y} gap={1} />}
        <button
          type="button"
          aria-expanded={open}
          onClick={() => !forceOpen && setOpen(!storedOpen)}
          className={cn("flex min-w-0 flex-1 items-center gap-2.5 py-1.5 pr-2 pl-2 text-left", ROW_FOCUS)}
        >
          <FolderCheck className="size-3.5 shrink-0 text-muted-foreground" />
          <span className={cn("min-w-0 flex-1 truncate", FOLDER_NAME)}>Done</span>
          <ChevronRight
            className={cn(
              "size-3.5 shrink-0 text-muted-foreground/70 opacity-0 transition group-hover:opacity-100",
              open && "rotate-90",
            )}
          />
          {threads.length > 0 && <span className="text-xs text-muted-foreground tabular-nums">{threads.length}</span>}
        </button>
      </div>
      {open && threads.length > 0 && (
        <div className="relative flex flex-col gap-1">
          {threads.map((thread, i) => (
            <TreeChild key={thread.info.id} level={0} last={i === threads.length - 1} glyphY={TOP_GLYPH_Y}>
              <AgentBranch agent={thread} depth={0} indent={1} matchHint={matchHints?.get(thread.info.id)} />
            </TreeChild>
          ))}
        </div>
      )}
    </div>
  );
}
