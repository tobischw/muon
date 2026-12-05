import { useShallow } from "zustand/react/shallow";
import { useTabs } from "@/features/workspace/tabs-store";
import { useWorkspace } from "@/store/workspace";

const LIMIT = 5;

/** The last few projects, newest first; a click opens its tab. */
export function RecentProjects() {
  const projects = useWorkspace(useShallow((s) => s.projects.slice(-LIMIT).reverse()));
  const openProject = useTabs((s) => s.openProject);
  if (projects.length === 0) return null;

  return (
    <section className="mx-auto mt-6 flex w-full max-w-md flex-col">
      <h2 className="px-3 pb-1 text-xs font-medium text-muted-foreground">Recent</h2>
      {projects.map((p) => (
        <button
          key={p.id}
          type="button"
          onClick={() => openProject(p.id)}
          className="flex items-baseline gap-3 rounded-md px-3 py-2 text-left hover:bg-accent"
        >
          <span className="shrink-0 font-medium">{p.name}</span>
          <span className="truncate text-sm text-muted-foreground">{p.path}</span>
        </button>
      ))}
    </section>
  );
}
