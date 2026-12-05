import { ArtifactsList, ArtifactView } from "@/features/artifacts";
import { PanelMessage } from "@/features/inspector/PanelMessage";
import { useThreadFor } from "../use-active-thread";
import type { PanelProps } from "./types";

export function ArtifactPanel({ params }: PanelProps<"artifact">) {
  return <ArtifactView agentId={params.agentId} path={params.path} />;
}

export function ArtifactsPanel({ params }: PanelProps<"artifacts">) {
  const rootId = useThreadFor(params.rootId);
  if (!rootId) return <PanelMessage>Open a thread to see its artifacts.</PanelMessage>;
  return <ArtifactsList agentId={rootId} />;
}
