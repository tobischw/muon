import { useMemo, useState } from "react";
import { useCommandState } from "cmdk";
import { Highlighted } from "@/components/search/Highlighted";
import { CommandGroup, CommandItem } from "@/components/ui/command";
import { StatusGlyph } from "@/features/agents/StatusGlyph";
import { openAgent } from "@/features/workspace/open";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import { recentPaletteThreads, searchPaletteThreads, threadItemValue, type PaletteThread } from "./threads";

/**
 * Threads of every project matching what's typed, or the most recent ones before anything is.
 * Selecting one opens it, switching to (or opening) its project's tab.
 */
export function ThreadsGroup({ run }: { run: (action: () => void) => () => void }) {
  const search = useCommandState((s) => s.search);
  const agents = useAgents((s) => s.agents);
  const projects = useWorkspace((s) => s.projects);
  // Read once per opening: only ranks recency, and the palette is short-lived.
  const [now] = useState(Date.now);

  const projectNames = useMemo(() => new Map(projects.map((p) => [p.id, p.name])), [projects]);
  const known = useMemo(() => new Set(projectNames.keys()), [projectNames]);
  const searching = search.trim() !== "";
  const rows: PaletteThread[] = useMemo(
    () =>
      searching
        ? searchPaletteThreads(agents, search, known, now)
        : recentPaletteThreads(agents, known).map((thread) => ({ thread, snippet: null })),
    [searching, agents, search, known, now],
  );

  if (rows.length === 0) return null;
  return (
    <CommandGroup heading={searching ? "Threads" : "Recent threads"}>
      {rows.map(({ thread, snippet }, rank) => (
        <CommandItem key={thread.info.id} value={threadItemValue(thread.info.id, rank)} onSelect={run(() => openAgent(thread.info.id))}>
          <StatusGlyph status={thread.status} />
          <div className="flex min-w-0 flex-1 flex-col">
            <div className="flex min-w-0 items-baseline gap-2">
              <span className="truncate">
                <Highlighted text={thread.info.title} query={search} />
              </span>
              <span className="ml-auto shrink-0 text-xs text-muted-foreground">{projectNames.get(thread.info.projectId)}</span>
            </div>
            {snippet && (
              <span className="truncate text-xs text-muted-foreground">
                <Highlighted text={snippet} query={search} />
              </span>
            )}
          </div>
        </CommandItem>
      ))}
    </CommandGroup>
  );
}
