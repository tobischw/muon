import { ChangesPanel as Changes } from "@/features/inspector/ChangesPanel";
import { PanelMessage } from "@/features/inspector/PanelMessage";
import { selectWorktreeVersion } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { useThreadFor } from "../use-active-thread";
import type { PanelProps } from "./types";

export function ChangesPanel({ params }: PanelProps<"changes">) {
  const rootId = useThreadFor(params.rootId);
  const title = useAgents((s) => (rootId ? (s.agents[rootId]?.info.title ?? "") : ""));
  const version = useAgents((s) => (rootId ? selectWorktreeVersion(s, rootId) : 0));
  if (!rootId) return <PanelMessage>Open a thread to see its changes.</PanelMessage>;
  return <Changes key={rootId} agentId={rootId} title={title} version={version} turn={params.turn} />;
}
