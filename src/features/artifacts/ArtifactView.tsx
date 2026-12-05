import type { ReactNode } from "react";
import type { AgentId } from "@/lib/protocol";
import { FilePreview } from "@/features/preview/FilePreview";
import { useArtifactVersion } from "./use-artifact";

interface ArtifactViewProps {
  agentId: AgentId;
  path: string;
  /** Host controls at the end of the header, e.g. a close button. */
  actions?: ReactNode;
}

/** An artifact at full size, filling its container. Follows the agent's rewrites. */
export function ArtifactView({ agentId, path, actions }: ArtifactViewProps) {
  const version = useArtifactVersion(agentId, path);
  return <FilePreview agentId={agentId} path={path} ephemeral version={version} actions={actions} />;
}
