// The project's memory, kept current.
import { useEffect, useState } from "react";
import { useLoad, type Load } from "@/hooks/use-load";
import { api } from "@/lib/api";
import type { ProjectId, ProjectMemory } from "@/lib/protocol";
import { useProjectNews } from "./use-project-news";

/**
 * Refetched when the engine says the memory changed (an agent or someone saved something, here or
 * on a shared project's host), and when Muon regains focus, since MEMORY.md may have been edited
 * by hand meanwhile.
 */
export function useProjectMemory(projectId: ProjectId): { load: Load<ProjectMemory>; refresh: () => void } {
  const news = useProjectNews(projectId, "memoryChanged");
  const [version, setVersion] = useState(0);
  useEffect(() => {
    const refresh = () => setVersion((v) => v + 1);
    window.addEventListener("focus", refresh);
    return () => window.removeEventListener("focus", refresh);
  }, []);
  const load = useLoad(`${news}:${version}`, () => api.projectMemory(projectId));
  return { load, refresh: () => setVersion((v) => v + 1) };
}
