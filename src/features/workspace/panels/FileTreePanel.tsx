import { PanelMessage } from "@/features/inspector/PanelMessage";
import { FileTree } from "@/features/inspector/tree/FileTree";
import { selectWorktreeVersion } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { useThreadFor } from "../use-active-thread";
import type { PanelProps } from "./types";

export function FileTreePanel({ params }: PanelProps<"fileTree">) {
  const threadId = useThreadFor(params.threadId);
  const version = useAgents((s) => (threadId ? selectWorktreeVersion(s, threadId) : 0));
  if (!threadId) return <PanelMessage>Open a thread to browse its worktree.</PanelMessage>;
  return <FileTree key={threadId} threadId={threadId} version={version} />;
}
