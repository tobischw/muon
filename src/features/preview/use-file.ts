// A file's contents (worktree or artifact), re-read whenever `version` changes.
import { api } from "@/lib/api";
import type { AgentId } from "@/lib/protocol";
import { useLoad, type Load } from "@/hooks/use-load";

export function useFileText(agentId: AgentId, path: string, version: number): Load<string> {
  return useLoad(`${agentId}\0${path}\0${version}`, () => api.readFile(agentId, path));
}

/** An image as a data: URL. */
export function useFileAsset(agentId: AgentId, path: string, version: number): Load<string> {
  return useLoad(`${agentId}\0${path}\0${version}`, () => api.readAsset(agentId, path));
}
