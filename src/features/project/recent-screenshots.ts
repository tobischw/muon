// Which threads to ask for screenshots, and which of theirs to show on the overview. Pure.
import type { AgentId, ArtifactFile, ProjectId } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";
import { isScreenshotArtifact } from "@/features/artifacts/kind";

/** When a thread last did something; a running thread is as recent as it gets. */
function lastActivity(agent: AgentState): number {
  return agent.activeSince !== null ? Infinity : (agent.endedAt ?? agent.startedAt);
}

/** The project's `limit` most recently active threads, most recent first. */
export function recentThreadIds(agents: Record<AgentId, AgentState>, projectId: ProjectId, limit: number): AgentId[] {
  return Object.values(agents)
    .filter((a) => a.info.parentId === null && a.info.kind !== "context" && a.info.projectId === projectId)
    .sort((a, b) => lastActivity(b) - lastActivity(a))
    .slice(0, limit)
    .map((a) => a.info.id);
}

export interface ThreadArtifacts {
  agentId: AgentId;
  files: readonly ArtifactFile[];
}

export interface ProjectScreenshot {
  agentId: AgentId;
  file: ArtifactFile;
}

/** The newest screenshots across threads. */
export function latestScreenshots(threads: readonly ThreadArtifacts[], limit: number): ProjectScreenshot[] {
  return threads
    .flatMap(({ agentId, files }) => files.filter((f) => isScreenshotArtifact(f.path)).map((file) => ({ agentId, file })))
    .sort((a, b) => b.file.modifiedAt - a.file.modifiedAt)
    .slice(0, limit);
}
