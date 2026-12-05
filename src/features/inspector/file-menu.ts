// Right-click menu of a worktree file or folder, shared by the file tree and the changes list.
import { AppWindow, Columns2, FileDiff, FolderOpen } from "lucide-react";
import type { AgentId } from "@/lib/protocol";
import type { MenuGroup } from "@/lib/menu";
import { copyText, revealInFinder } from "@/lib/os";
import { useAgents } from "@/store/agents-store";
import { discardItem, fileChatItems } from "@/features/file-chat/menu";
import { detachSpec, openPanel } from "@/features/workspace/open";
import type { PanelSpec } from "@/features/workspace/panels";

export interface FileMenuTarget {
  /** The thread whose worktree holds the file. */
  agentId: AgentId;
  /** Relative to the worktree. */
  path: string;
  folder?: boolean;
  /** Has uncommitted changes, so a diff exists. */
  changed?: boolean;
  /** Deleted in the worktree: only its diff and path remain. */
  deleted?: boolean;
}

export function fileMenu({ agentId, path, folder = false, changed = false, deleted = false }: FileMenuTarget): MenuGroup[] {
  const spec: PanelSpec = { kind: "file", agentId, path };
  const absolute = absolutePath(agentId, path);
  const openable = !folder && !deleted;
  return [
    [
      openable && { label: "Open", onSelect: () => openPanel(spec, { keep: true }) },
      openable && { label: "Open to the side", icon: Columns2, onSelect: () => openPanel(spec, { keep: true, beside: true }) },
      openable && { label: "Open in new tab", icon: AppWindow, onSelect: () => detachSpec(spec) },
    ],
    [
      changed &&
        !folder && { label: "Show diff", icon: FileDiff, onSelect: () => openPanel({ kind: "diff", agentId, path }, { keep: true }) },
    ],
    openable ? fileChatItems(agentId, path) : [],
    [
      absolute !== null && { label: "Copy path", onSelect: () => copyText(absolute) },
      { label: "Copy relative path", onSelect: () => copyText(path) },
    ],
    [absolute !== null && !deleted && { label: "Reveal in Finder", icon: FolderOpen, onSelect: () => revealInFinder(absolute) }],
    folder ? [] : discardItem(agentId, path, changed),
  ];
}

function absolutePath(agentId: AgentId, path: string): string | null {
  const root = useAgents.getState().agents[agentId]?.info.cwd;
  return root ? `${root.replace(/\/+$/, "")}/${path}` : null;
}
