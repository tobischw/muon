// Which artifacts tool calls touched, so views know when to re-read.
import { isArtifactPath, type AgentId, type ToolCall, type ToolResult } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";
import { NO_FILES, splitFileRefs } from "@/features/chat/items/media/file-refs";

/** Artifact paths a tool call names in its title, edited, or produced as images. */
export function artifactPathsOf(call: ToolCall, result: ToolResult | null): string[] {
  const inTitle = splitFileRefs(call.title, NO_FILES).flatMap(({ ref }) => (ref ? [ref.path] : []));
  const paths = [...inTitle, ...(result?.patch ? [result.patch.path] : []), ...(result?.images ?? [])];
  return [...new Set(paths.filter(isArtifactPath))];
}

/** Results never change once set, so their paths are worked out once (this runs on every store update). */
const pathsByResult = new WeakMap<ToolResult, string[]>();

function finishedPaths(call: ToolCall, result: ToolResult): string[] {
  let paths = pathsByResult.get(result);
  if (!paths) {
    paths = artifactPathsOf(call, result);
    pathsByResult.set(result, paths);
  }
  return paths;
}

/** The agents of the thread `agentId` belongs to (artifacts are shared across it). */
export function threadAgents(agents: Record<AgentId, AgentState>, agentId: AgentId): AgentState[] {
  const rootId = agents[agentId]?.info.rootId;
  return rootId ? Object.values(agents).filter((a) => a.info.rootId === rootId) : [];
}

/**
 * The seq of the latest finished tool call that touched `path` (or any artifact when
 * omitted), or 0 if none did. Changes exactly when an artifact may have been rewritten.
 */
export function lastArtifactTouch(agents: readonly AgentState[], path?: string): number {
  return Math.max(lastWrite(agents, path), lastDeletion(agents, path));
}

/** Whether `path` was deleted after the last tool call that wrote it. */
export function isArtifactDeleted(agents: readonly AgentState[], path: string): boolean {
  const deleted = lastDeletion(agents, path);
  return deleted > 0 && deleted > lastWrite(agents, path);
}

function lastDeletion(agents: readonly AgentState[], path?: string): number {
  let latest = 0;
  for (const agent of agents) {
    for (const [deleted, seq] of Object.entries(agent.deletedArtifacts)) {
      if (!path || deleted === path) latest = Math.max(latest, seq);
    }
  }
  return latest;
}

function lastWrite(agents: readonly AgentState[], path?: string): number {
  let latest = 0;
  for (const agent of agents) {
    for (let i = agent.transcript.length - 1; i >= 0; i--) {
      const item = agent.transcript[i];
      const seq = Number(item.key);
      if (seq <= latest) break;
      // Files an external agent sent are saved as artifacts when its reply ends.
      if (item.kind === "external" && item.received.some((f) => !path || f.path === path)) {
        latest = seq;
        break;
      }
      if (item.kind !== "tool" || !item.result) continue;
      const paths = finishedPaths(item.call, item.result);
      if (path ? paths.includes(path) : paths.length > 0) {
        latest = seq;
        break;
      }
    }
  }
  return latest;
}
