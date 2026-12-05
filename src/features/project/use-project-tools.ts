// The project's MCP servers and hook files, kept current.
import { useEffect, useState } from "react";
import { useLoad, type Load } from "@/hooks/use-load";
import { api, onEngineEvent } from "@/lib/api";
import type { McpServerStatus, ProjectHookFileStatus, ProjectId } from "@/lib/protocol";
import { changesServers } from "./tools-and-hooks";

/** Refetched when a server starts, stops or fails, an approval changes, or the active extensions do. */
export function useMcpServers(projectId: ProjectId | null): Load<McpServerStatus[]> {
  const [version, setVersion] = useState(0);
  useEffect(() => {
    if (!projectId) return;
    const unlisten = onEngineEvent((event) => {
      if (changesServers(event, projectId)) setVersion((v) => v + 1);
    });
    return () => void unlisten.then((stop) => stop());
  }, [projectId]);
  return useLoad(projectId && `${projectId}:${version}`, () => api.mcpServers(projectId!));
}

/**
 * The engine sends no event when a hook file changes, so this refetches when Muon regains focus
 * (the user was likely editing it) and when `refresh` is called after a decision.
 */
export function useProjectHooks(projectId: ProjectId): { load: Load<ProjectHookFileStatus[]>; refresh: () => void } {
  const [version, setVersion] = useState(0);
  useEffect(() => {
    const onFocus = () => setVersion((v) => v + 1);
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, []);
  const load = useLoad(`${projectId}:${version}`, () => api.projectHooks(projectId));
  return { load, refresh: () => setVersion((v) => v + 1) };
}
