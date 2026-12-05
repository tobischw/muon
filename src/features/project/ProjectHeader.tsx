import { toast } from "sonner";
import { useShallow } from "zustand/react/shallow";
import type { Project } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import { CopyButton } from "@/features/preferences/CopyButton";
import { ModelName } from "@/features/providers";
import { selectProjectCounts } from "./context-agents";

/** Name, folder, a one-line census of the project, and its own model for new threads, if it has one. */
export function ProjectHeader({ project }: { project: Project }) {
  const { threads, running } = useAgents(useShallow((s) => selectProjectCounts(s, project.id)));

  return (
    <header className="flex flex-col gap-1 border-b px-4 py-3">
      <h1 className="truncate text-base font-semibold tracking-tight">{project.name}</h1>
      <div className="flex min-w-0 items-center gap-1">
        <span className="selectable min-w-0 truncate font-mono text-xs text-muted-foreground" title={project.path}>
          {project.path}
        </span>
        <CopyButton text={project.path} label="Copy path" />
      </div>
      <p className="text-xs text-muted-foreground">
        {project.isGit ? "Git" : "No git"} · {plural(threads, "thread")}
        {running > 0 && <span className="text-status-working"> · {running} running</span>}
      </p>
      {project.defaultModel && <ProjectModel project={project} model={project.defaultModel} />}
    </header>
  );
}

function ProjectModel({ project, model }: { project: Project; model: string }) {
  const setProjectModel = useWorkspace((s) => s.setProjectModel);
  const clear = () =>
    setProjectModel(project.id, null).catch((err) =>
      toast.error("Couldn't change the project's model", { description: String(err) }),
    );

  return (
    <p className="flex min-w-0 items-baseline gap-1 text-xs text-muted-foreground">
      <span className="shrink-0">New threads use</span>
      <span className="min-w-0 text-foreground">
        <ModelName id={model} />
      </span>
      <span className="shrink-0">·</span>
      <button type="button" onClick={() => void clear()} className="shrink-0 hover:text-foreground hover:underline">
        Use the global default
      </button>
    </p>
  );
}

function plural(n: number, word: string): string {
  return `${n} ${word}${n === 1 ? "" : "s"}`;
}
