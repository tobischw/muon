// The `when` keys for what's in front: the active thread and its project, for ⌘K, composer buttons
// and `/` (menus build theirs from what was right-clicked, in `menus.ts`).
import { useMemo } from "react";
import { useActiveThreadId } from "@/features/workspace/use-active-thread";
import type { AgentState } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { useExtensions } from "../store";
import { isSharedProject } from "./menu-items";
import { threadContext } from "./menus";
import type { WhenContext } from "./when";

/** The keys for `agent`'s thread, or just its project's without one. */
export function useWhenContext(agent: AgentState | null | undefined): WhenContext {
  const projectId = useExtensions((s) => s.projectId);
  return useMemo(() => {
    if (agent) return threadContext(agent, isSharedProject(agent.info.projectId));
    return { "project.shared": projectId !== null && isSharedProject(projectId) };
  }, [agent, projectId]);
}

/** The keys for the active thread. */
export function useActiveWhenContext(): WhenContext {
  const threadId = useActiveThreadId();
  return useWhenContext(useAgents((s) => (threadId ? s.agents[threadId] : undefined)));
}
