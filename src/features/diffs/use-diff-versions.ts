// Loads the two sides of a diff tab, whichever change it shows.
import { useLoad, type Load } from "@/hooks/use-load";
import { api } from "@/lib/api";
import type { AgentId, FileVersions, Patch } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { useFileVersion } from "@/store/disk-changes-store";
import type { DiffSource } from "./source";
import { fencedDiffs, patchVersions, unifiedDiffVersions } from "./versions";

/** A file's change: live against the thread's start, one turn's, or one transcript step's. */
export function useDiffVersions(agentId: AgentId, path: string, source?: DiffSource): Load<FileVersions> {
  // Only the live diff follows the worktree; a step is fixed once it happened.
  const threadId = useAgents((s) => s.agents[agentId]?.info.rootId ?? agentId);
  const version = useFileVersion(source ? null : threadId, path);
  const step = useAgents((s) => stepOf(s.agents[agentId], source));
  const { key, load } = loader(agentId, path, source, step);
  return useLoad(key, load, version);
}

function loader(
  agentId: AgentId,
  path: string,
  source: DiffSource | undefined,
  step: Patch | string | null,
): { key: string; load: () => Promise<FileVersions> } {
  const at = `${agentId}\0${path}`;
  if (!source) return { key: `live\0${at}`, load: () => api.fileVersions(agentId, path) };
  if ("turn" in source) {
    return { key: `turn\0${at}\0${source.turn}`, load: () => api.turnFileVersions(agentId, source.turn, path) };
  }
  if ("callId" in source) {
    const patch = typeof step === "object" ? step : null;
    return {
      key: `call\0${at}\0${source.callId}\0${patch ? "" : "gone"}`,
      load: async () => {
        if (!patch) throw new Error("This edit is no longer in the transcript.");
        return patchVersions(patch, await api.readFile(agentId, path).catch(() => null));
      },
    };
  }
  const block = typeof step === "string" ? fencedDiffs(step)[source.block] : undefined;
  return {
    key: `block\0${at}\0${source.itemKey}\0${source.block}\0${block ?? ""}`,
    load: async () => {
      if (block === undefined) throw new Error("This diff is no longer in the transcript.");
      return unifiedDiffVersions(block, path);
    },
  };
}

/** The patch of a call, or the text of an item, that a step source points at. */
function stepOf(agent: AgentState | undefined, source: DiffSource | undefined): Patch | string | null {
  if (!agent || !source || "turn" in source) return null;
  for (const item of agent.transcript) {
    if ("callId" in source && item.kind === "tool" && item.call.id === source.callId) return item.result?.patch ?? null;
    if ("itemKey" in source && item.key === source.itemKey && (item.kind === "text" || item.kind === "thinking")) return item.text;
  }
  return null;
}
