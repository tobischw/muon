import { ChangesPanel as Changes } from "@/features/inspector/ChangesPanel";
import { PanelMessage } from "@/features/inspector/PanelMessage";
import { useAgents } from "@/store/agents-store";
import { useWorktreeVersion } from "@/store/disk-changes-store";
import { useThreadFor } from "../use-active-thread";
import type { PanelProps } from "./types";

export function ChangesPanel({ params }: PanelProps<"changes">) {
  const rootId = useThreadFor(params.rootId);
  const title = useAgents((s) => (rootId ? (s.agents[rootId]?.info.title ?? "") : ""));
  const version = useWorktreeVersion(rootId);
  if (!rootId) return <PanelMessage>Open a thread to see its changes.</PanelMessage>;
  return <Changes key={rootId} agentId={rootId} title={title} version={version} turn={params.turn} />;
}
