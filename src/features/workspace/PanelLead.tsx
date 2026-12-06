import { artifactIcon, artifactKind } from "@/features/artifacts";
import { agentColor } from "@/features/agents/status";
import { Favicon } from "@/features/browser/Favicon";
import { StatusGlyph } from "@/features/agents/StatusGlyph";
import { fileIcon } from "@/features/inspector/tree/file-icons";
import { fileName } from "@/lib/path";
import { selectIsFocusFile } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { cn } from "@/lib/utils";
import { ExtensionPanelIcon } from "./ExtensionPanelIcon";
import { PANEL_ICONS } from "./panel-icons";
import type { PanelSpec } from "./panels";

/**
 * A panel's icon, in its tab and in the activity bar: an agent's status glyph, a file's type, an
 * artifact's kind, a page's favicon, an extension panel's own icon, else its kind's icon. `className` sizes and
 * colors the icon; the status glyph keeps its status color.
 */
export function PanelLead({ spec, className }: { spec: PanelSpec; className?: string }) {
  if (spec.kind === "agent") return <AgentLead agentId={spec.agentId} className={className} />;
  if (spec.kind === "file") return <FileLead agentId={spec.agentId} path={spec.path} className={className} />;
  if (spec.kind === "browser") return <Favicon src={spec.icon} className={cn("shrink-0", className)} />;
  if (spec.kind === "extension") return <ExtensionPanelIcon extensionId={spec.extensionId} panelId={spec.panelId} className={cn("shrink-0", className)} />;
  const Icon = spec.kind === "artifact" ? artifactIcon(artifactKind(spec.path)) : PANEL_ICONS[spec.kind];
  return <Icon className={cn("shrink-0", className)} />;
}

/** Its status glyph; the agent icon until the agent is known. */
function AgentLead({ agentId, className }: { agentId: string; className?: string }) {
  const status = useAgents((s) => s.agents[agentId]?.status);
  if (!status) {
    const Icon = PANEL_ICONS.agent;
    return <Icon className={cn("shrink-0", className)} />;
  }
  return <StatusGlyph status={status} />;
}

/** A file's type icon, marked in its thread's color while a conversation is about it. */
function FileLead({ agentId, path, className }: { agentId: string; path: string; className?: string }) {
  const color = useAgents((s) => {
    const threadId = s.agents[agentId]?.info.rootId ?? agentId;
    return selectIsFocusFile(s, threadId, path) ? (s.agents[threadId]?.info.color ?? null) : null;
  });
  const Icon = fileIcon(fileName(path));
  return (
    <span className="relative shrink-0">
      <Icon className={className} />
      {color !== null && (
        <span
          aria-label="In a conversation"
          className="absolute -right-0.5 -bottom-0.5 size-1.5 rounded-full ring-1 ring-background"
          style={{ background: agentColor(color) }}
        />
      )}
    </span>
  );
}
