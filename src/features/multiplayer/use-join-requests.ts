// Hooks over the people waiting to be let in: the current ones, and the names of their projects.
import { useMemo } from "react";
import { useNow } from "@/hooks/use-now";
import type { ProjectId } from "@/lib/protocol";
import { useRunners } from "@/features/runners/store";
import { useWorkspace } from "@/store/workspace";
import { projectNameOf } from "./join-requests";
import { currentWaiting, type WaitingPerson } from "./requests";
import { useRequests } from "./store";

/** Requests that haven't lapsed; a coarse clock is enough to drop them after their 15 minutes. */
export function useCurrentRequests(): WaitingPerson[] {
  const waiting = useRequests((s) => s.waiting);
  const now = useNow(waiting.length > 0, 30_000);
  return useMemo(() => currentWaiting({ waiting, offers: [] }, now), [waiting, now]);
}

/** How many people wait to join `projectId`. */
export function useRequestCount(projectId: ProjectId): number {
  return useCurrentRequests().filter((p) => p.projectId === projectId).length;
}

/** The name of the project a request is for; null for a request to join the host itself. */
export function useRequestProjectName(projectId: ProjectId): string | null {
  const projects = useWorkspace((s) => s.projects);
  const runners = useRunners((s) => s.list);
  return projectNameOf(projectId, projects, runners);
}
