// Which worktree the transcript's paths resolve against, and the files it holds.
import { createContext, useContext, useEffect } from "react";
import type { AgentId } from "@/lib/protocol";
import { selectWorktreeVersion } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { useFileIndex as useFileIndexStore } from "@/store/file-index";
import { useTranscriptAgentId } from "../../transcript-agent";
import { NO_FILES } from "./file-refs";

/** The agent whose transcript is rendering; its thread's worktree is where paths live. */
export function useWorktreeAgent(): AgentId | null {
  return useTranscriptAgentId();
}

/**
 * The files in the agent's thread worktree, or null until loaded. Uses the
 * shared file index, which reloads when the thread's worktree changes.
 */
export function useFileIndex(agentId: AgentId | null): ReadonlySet<string> | null {
  const threadId = useAgents((s) => (agentId ? (s.agents[agentId]?.info.rootId ?? null) : null));
  const version = useAgents((s) => (threadId ? selectWorktreeVersion(s, threadId) : 0));
  const ensure = useFileIndexStore((s) => s.ensure);
  useEffect(() => {
    if (threadId) ensure(threadId, version);
  }, [threadId, version, ensure]);
  return useFileIndexStore((s) => (threadId ? (s.byThread[threadId]?.set ?? null) : null));
}

/**
 * The worktree's files, looked up once for a whole view (`WorktreeFiles`). Every linked path in a
 * transcript needs them; each subscribing on its own made thousands of store listeners.
 */
export const WorktreeFilesContext = createContext<ReadonlySet<string> | null>(null);

/** The files that paths in rendered text resolve against; none outside a `WorktreeFiles`. */
export function useWorktreeFiles(): ReadonlySet<string> {
  return useContext(WorktreeFilesContext) ?? NO_FILES;
}
