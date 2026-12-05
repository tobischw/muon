// Right-click menu of an artifact, wherever it's shown.
import { ExternalLink, Trash2 } from "lucide-react";
import type { AgentId } from "@/lib/protocol";
import type { MenuGroup } from "@/lib/menu";
import { requestDeleteArtifact } from "./delete";
import { openArtifact } from "./open";

export function artifactMenu(agentId: AgentId, path: string): MenuGroup[] {
  return [
    [{ label: "Open", icon: ExternalLink, onSelect: () => openArtifact(agentId, path) }],
    [{ label: "Delete…", icon: Trash2, destructive: true, onSelect: () => requestDeleteArtifact(agentId, path) }],
  ];
}
