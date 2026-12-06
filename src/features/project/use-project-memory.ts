// The project's memory, kept current.
import { useEffect, useState } from "react";
import { useLoad, type Load } from "@/hooks/use-load";
import { api, onEngineEvent } from "@/lib/api";
import type { ProjectId, ProjectMemory } from "@/lib/protocol";

/**
 * Refetched when the engine says the memory changed (an agent or the user saved something), and
 * when Muon regains focus, since MEMORY.md may have been edited by hand meanwhile.
 */
export function useProjectMemory(projectId: ProjectId): { load: Load<ProjectMemory>; refresh: () => void } {
  const [version, setVersion] = useState(0);
  useEffect(() => {
    const refresh = () => setVersion((v) => v + 1);
    const unlisten = onEngineEvent((event) => {
      if (event.type === "memoryChanged" && event.projectId === projectId) refresh();
    });
    window.addEventListener("focus", refresh);
    return () => {
      window.removeEventListener("focus", refresh);
      void unlisten.then((stop) => stop());
    };
  }, [projectId]);
  const load = useLoad(`${projectId}:${version}`, () => api.projectMemory(projectId));
  return { load, refresh: () => setVersion((v) => v + 1) };
}
