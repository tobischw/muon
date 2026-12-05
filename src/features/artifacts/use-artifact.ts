// Artifact contents, re-read whenever a tool call in the thread touches them.
import { api } from "@/lib/api";
import type { AgentId, ArtifactFile } from "@/lib/protocol";
import { useLoad, type Load } from "@/hooks/use-load";
import { useAgents } from "@/store/agents-store";
import { useFileAsset, useFileText } from "@/features/preview/use-file";
import { lastArtifactTouch, threadAgents } from "./touches";

/** Changes whenever a finished tool call touched `path` (or any artifact, when omitted). */
export function useArtifactVersion(agentId: AgentId, path?: string): number {
  return useAgents((s) => lastArtifactTouch(threadAgents(s.agents, agentId), path));
}

export function useArtifactText(agentId: AgentId, path: string): Load<string> {
  return useFileText(agentId, path, useArtifactVersion(agentId, path));
}

/** An image artifact as a data: URL. */
export function useArtifactAsset(agentId: AgentId, path: string): Load<string> {
  return useFileAsset(agentId, path, useArtifactVersion(agentId, path));
}

/** The thread's artifacts, newest first. */
export function useArtifactList(agentId: AgentId): Load<ArtifactFile[]> {
  const version = useArtifactVersion(agentId);
  return useLoad(`${agentId}\0${version}`, () =>
    api.listArtifacts(agentId).then((files) => [...files].sort((a, b) => b.modifiedAt - a.modifiedAt)),
  );
}
