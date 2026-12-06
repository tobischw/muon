import { useMemo, useRef, useState } from "react";
import { useCommandState } from "cmdk";
import { Highlighted } from "@/components/search/Highlighted";
import { CommandGroup, CommandItem } from "@/components/ui/command";
import { StatusGlyph } from "@/features/agents/StatusGlyph";
import { openAgent } from "@/features/workspace/open";
import type { ProjectId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import { paletteRows, sameRows, threadItemValue, type PaletteRow } from "./threads";

/**
 * Threads of every project matching what's typed, or the most recent ones before anything is.
 * Selecting one opens it, switching to (or opening) its project's tab.
 */
export function ThreadsGroup({ run }: { run: (action: () => void) => () => void }) {
  const search = useCommandState((s) => s.search);
  const projects = useWorkspace((s) => s.projects);
  // Read once per opening: only ranks recency, and the palette is short-lived.
  const [now] = useState(Date.now);

  const projectNames = useMemo(() => new Map(projects.map((p) => [p.id, p.name])), [projects]);
  const known = useMemo(() => new Set(projectNames.keys()), [projectNames]);
  const rows = useRows(search, known, now);

  if (rows.length === 0) return null;
  return (
    <CommandGroup heading={search.trim() !== "" ? "Threads" : "Recent threads"}>
      {rows.map((row, rank) => (
        <CommandItem key={row.id} value={threadItemValue(row.id, rank)} onSelect={run(() => openAgent(row.id))}>
          <StatusGlyph status={row.status} />
          <div className="flex min-w-0 flex-1 flex-col">
            <div className="flex min-w-0 items-baseline gap-2">
              <span className="truncate">
                <Highlighted text={row.title} query={search} />
              </span>
              <span className="ml-auto shrink-0 text-xs text-muted-foreground">{projectNames.get(row.projectId)}</span>
            </div>
            {row.snippet && (
              <span className="truncate text-xs text-muted-foreground">
                <Highlighted text={row.snippet} query={search} />
              </span>
            )}
          </div>
        </CommandItem>
      ))}
    </CommandGroup>
  );
}

/**
 * The rows, worked out again as agents change but kept while they show the same: agents stream
 * many updates a second, and most change nothing a row shows, so ⌘K doesn't re-render for them.
 */
function useRows(search: string, projects: ReadonlySet<ProjectId>, now: number): PaletteRow[] {
  const last = useRef<PaletteRow[]>([]);
  return useAgents((s) => {
    const rows = paletteRows(s.agents, search, projects, now);
    return sameRows(last.current, rows) ? last.current : (last.current = rows);
  });
}
