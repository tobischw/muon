import { useState } from "react";
import { toast } from "sonner";
import { useLoad, type Load } from "@/hooks/use-load";
import { api } from "@/lib/api";
import type { ProjectContext, ProjectId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { selectContextVersion } from "./context-agents";

interface ProjectContextState {
  load: Load<ProjectContext | null>;
  /** Saves the user's text as the document; resolves false (after a toast) if that failed. */
  save: (text: string) => Promise<boolean>;
}

/** The project's context document, refetched whenever a context agent saves a new one. */
export function useProjectContext(projectId: ProjectId): ProjectContextState {
  const version = useAgents((s) => selectContextVersion(s, projectId));
  const fetched = useLoad(`${projectId}:${version}`, () => api.projectContext(projectId));
  const [saved, setSaved] = useState<ProjectContext | null>(null);

  const save = async (text: string) => {
    try {
      setSaved(await api.setProjectContext(projectId, text));
      return true;
    } catch (err) {
      toast.error("Couldn't save the project context", { description: String(err) });
      return false;
    }
  };

  return { load: newest(fetched, saved), save };
}

/** What the user just saved wins until the engine has something newer. */
function newest(fetched: Load<ProjectContext | null>, saved: ProjectContext | null): Load<ProjectContext | null> {
  if (!saved) return fetched;
  if (fetched.status === "ready" && fetched.data && fetched.data.updatedAt >= saved.updatedAt) return fetched;
  return { status: "ready", data: saved };
}
