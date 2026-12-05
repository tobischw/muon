// Right-click menu of an artifact, wherever it's shown: the same ways to open it as a file has.
import { AppWindow, Columns2, Trash2 } from "lucide-react";
import type { AgentId } from "@/lib/protocol";
import type { MenuGroup } from "@/lib/menu";
import { copyText } from "@/lib/os";
import { detachSpec } from "@/features/workspace/open";
import { requestDeleteArtifact } from "./delete";
import { openArtifact } from "./open";

export function artifactMenu(agentId: AgentId, path: string): MenuGroup[] {
  return [
    [
      { label: "Open", onSelect: () => openArtifact(agentId, path) },
      { label: "Open to the side", icon: Columns2, onSelect: () => openArtifact(agentId, path, { beside: true }) },
      { label: "Open in new tab", icon: AppWindow, onSelect: () => detachSpec({ kind: "artifact", agentId, path }) },
    ],
    // Agents read "artifact:" paths directly, so this is the path to paste into a message.
    [{ label: "Copy path", onSelect: () => copyText(path) }],
    [{ label: "Delete…", icon: Trash2, destructive: true, onSelect: () => requestDeleteArtifact(agentId, path) }],
  ];
}
