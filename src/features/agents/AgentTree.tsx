import { useMemo } from "react";
import { useShallow } from "zustand/react/shallow";
import type { AgentId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { selectActiveThreads, selectDoneThreads } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import { REFERENCE_DROP_ATTR } from "@/features/workspace/drag";
import { useActiveProject } from "@/features/workspace/tabs-store";
import { AgentBranch } from "./AgentBranch";
import { DoneSection } from "./DoneSection";
import { FolderBranch } from "./FolderBranch";
import { useFolderDragActive } from "./folder-drag";
import { buildFolderTree, folderPaths } from "./folders";
import { useProjectFolders } from "./folders-store";
import { filterFolderTree, searchThreads } from "./thread-search";
import { sortThreads, sortThreadsTree } from "./thread-sort";
import { useThreadSearch, useThreadSort } from "./thread-view-store";
import { useFolderDrop } from "./use-folder-drop";

/**
 * Threads of the current project, each with its subagents and forks nested below: pinned ones first,
 * then folders, then threads in no folder; Done ones last. Dropping a thread here, outside any
 * folder, takes it out of its folder. While searching, matches include Done threads and other projects.
 */
export function AgentTree() {
  const projectId = useActiveProject();
  const agents = useAgents((s) => s.agents);
  const threads = useAgents(useShallow((s) => selectActiveThreads(s, projectId)));
  const doneThreads = useAgents(useShallow((s) => selectDoneThreads(s, projectId)));
  const projects = useWorkspace((s) => s.projects);
  const folders = useProjectFolders(projectId);
  const sort = useThreadSort((s) => s.sort);
  const query = useThreadSearch((s) => s.query);
  const dragging = useFolderDragActive((s) => s.active);
  const root = useFolderDrop(projectId, folders, () => ({ kind: "into", folderId: null }));

  const searching = query.trim() !== "";

  const folderPathById = useMemo(
    () => new Map(folderPaths(folders).map(({ folder, path }) => [folder.id, path])),
    [folders],
  );

  const projectNames = useMemo(() => new Map(projects.map((p) => [p.id, p.name])), [projects]);

  const view = useMemo(() => {
    const pinnedAll = sortThreads(
      threads.filter((t) => t.pinned),
      sort,
      agents,
    );
    const unpinnedAll = threads.filter((t) => !t.pinned);
    const sortedTree = sortThreadsTree(buildFolderTree(folders, unpinnedAll), sort, agents);

    if (!searching) {
      return {
        pinned: pinnedAll,
        tree: sortedTree,
        matchedDone: undefined as typeof doneThreads | undefined,
        otherMatches: [] as { thread: (typeof threads)[number]; snippet: string | null }[],
        matchHints: undefined as Map<AgentId, string | null> | undefined,
      };
    }

    const activeMatches = searchThreads(threads, query, agents, folderPathById);
    const doneMatches = searchThreads(doneThreads, query, agents, folderPathById);
    const matchHints = new Map<AgentId, string | null>();
    const activeMatchedIds = new Set<AgentId>();
    for (const m of activeMatches) {
      activeMatchedIds.add(m.thread.info.id);
      matchHints.set(m.thread.info.id, m.snippet);
    }
    for (const m of doneMatches) {
      matchHints.set(m.thread.info.id, m.snippet);
    }

    const otherThreads = Object.values(agents).filter(
      (a) => (a.info.parentId === null || !agents[a.info.parentId]) && a.info.projectId !== projectId,
    );
    const otherMatches = searchThreads(sortThreads(otherThreads, sort, agents), query, agents);

    return {
      pinned: pinnedAll.filter((t) => activeMatchedIds.has(t.info.id)),
      tree: filterFolderTree(sortedTree, query, activeMatchedIds),
      matchedDone: doneMatches.map((m) => m.thread),
      otherMatches,
      matchHints,
    };
  }, [threads, doneThreads, folders, sort, agents, searching, query, folderPathById, projectId]);

  if (!searching && threads.length === 0 && folders.length === 0 && doneThreads.length === 0) {
    return <p className="px-3 py-2 text-sm text-muted-foreground">No threads yet.</p>;
  }

  const hasCurrentMatches =
    view.pinned.length > 0 ||
    view.tree.folders.length > 0 ||
    view.tree.threads.length > 0 ||
    (view.matchedDone?.length ?? 0) > 0;

  if (searching && !hasCurrentMatches && view.otherMatches.length === 0) {
    return <p className="px-3 py-2 text-sm text-muted-foreground">No matching threads.</p>;
  }

  return (
    <div
      {...root.handlers}
      // While a thread or folder is dragged, the tree takes the drop rather than the dock.
      {...(dragging && { [REFERENCE_DROP_ATTR]: "" })}
      className={cn("flex min-h-full flex-col gap-px rounded-md", root.over && "bg-accent/40")}
    >
      {!searching && threads.length === 0 && (
        <p className="px-3 py-2 text-sm text-muted-foreground">All threads are done.</p>
      )}
      {view.pinned.map((thread) => (
        <AgentBranch key={thread.info.id} agent={thread} depth={0} matchHint={view.matchHints?.get(thread.info.id)} />
      ))}
      {/* A hairline sets pinned threads off from the rest. */}
      {view.pinned.length > 0 && (view.tree.folders.length > 0 || view.tree.threads.length > 0) && (
        <div aria-hidden className="mx-2 my-1 border-b" />
      )}
      {projectId &&
        view.tree.folders.map((node) => (
          <FolderBranch
            key={node.folder.id}
            node={node}
            projectId={projectId}
            folders={folders}
            forceExpanded={searching}
            matchHints={view.matchHints}
          />
        ))}
      {view.tree.threads.map((thread) => (
        <AgentBranch key={thread.info.id} agent={thread} depth={0} matchHint={view.matchHints?.get(thread.info.id)} />
      ))}
      <DoneSection
        projectId={projectId}
        sort={sort}
        threadsOverride={view.matchedDone}
        forceOpen={searching}
        matchHints={view.matchHints}
      />
      {searching && view.otherMatches.length > 0 && (
        <section className="mt-3 flex flex-col gap-px">
          <div className="flex items-center gap-1.5 px-2 py-1 text-xs font-medium text-muted-foreground">
            Other projects
            <span className="rounded-full bg-muted px-1.5 text-[11px] tabular-nums">{view.otherMatches.length}</span>
          </div>
          {view.otherMatches.map(({ thread, snippet }) => (
            <AgentBranch
              key={thread.info.id}
              agent={thread}
              depth={0}
              matchHint={snippet}
              projectLabel={projectNames.get(thread.info.projectId) ?? null}
            />
          ))}
        </section>
      )}
    </div>
  );
}
