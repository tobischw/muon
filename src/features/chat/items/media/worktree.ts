// Which worktree the transcript's paths resolve against, and the files it holds.
import { useEffect } from "react";
import type { AgentId } from "@/lib/protocol";
import { selectWorktreeVersion } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { useFileIndex as useFileIndexStore } from "@/store/file-index";
import { useTranscriptAgentId } from "../../transcript-agent";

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
