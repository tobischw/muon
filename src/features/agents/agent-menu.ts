// Right-click menu of an agent in the threads tree.
import { AppWindow, Archive, ArchiveRestore, Columns2, EyeOff, GitFork, Pencil, Pin, PinOff, RefreshCw, Square, Trash2 } from "lucide-react";
import { isActive, latestCheckpointTurn, type AgentState } from "@/store/agents";
import type { MenuGroup } from "@/lib/menu";
import { copyText } from "@/lib/os";
import { archiveThread, forkAt, pinThread, stopAgent } from "@/features/chat/actions";
import { rebuildContext } from "@/features/project/actions";
import { detachSpec, openAgent } from "@/features/workspace/open";
import { requestDelete } from "./delete-thread";
import { requestRename } from "./rename-thread";
import { useContextRow } from "./context-row-store";
import { moveToFolderItem } from "./folder-menu";

/** `open: false` leaves out the ways to open it, for its own view's menu. */
export function agentMenu(agent: AgentState, { open = true }: { open?: boolean } = {}): MenuGroup[] {
  const { id, kind, branch, projectId } = agent.info;
  // Threads, forks and context agents; not subagents.
  const isThread = kind !== "subagent";
  const active = isActive(agent.status);
  const forkTurn = kind === "subagent" ? null : latestCheckpointTurn(agent);
  return [
    [
      open && { label: "Open", onSelect: () => openAgent(id, { keep: true }) },
      open && { label: "Open to the side", icon: Columns2, onSelect: () => openAgent(id, { keep: true, beside: true }) },
      { label: "Open in new tab", icon: AppWindow, onSelect: () => detachSpec({ kind: "agent", agentId: id }) },
    ],
    [
      forkTurn !== null && { label: "Fork from latest checkpoint", icon: GitFork, onSelect: () => void forkAt(id, forkTurn) },
      kind === "context" &&
        !active && { label: "Rebuild project context", icon: RefreshCw, onSelect: () => void rebuildContext(projectId) },
      kind === "context" && {
        label: "Hide from sidebar",
        icon: EyeOff,
        onSelect: () => useContextRow.getState().setHidden(projectId, true),
      },
    ],
    [
      (kind === "thread" || kind === "fork") && { label: "Rename…", icon: Pencil, onSelect: () => requestRename(id) },
      isThread &&
        (agent.pinned
          ? { label: "Unpin", icon: PinOff, onSelect: () => void pinThread(id, false) }
          : { label: "Pin", icon: Pin, onSelect: () => void pinThread(id, true) }),
      moveToFolderItem(agent),
      isThread &&
        (agent.archived
          ? { label: "Reopen", icon: ArchiveRestore, onSelect: () => void archiveThread(id, false) }
          : { label: "Move to Done", icon: Archive, onSelect: () => void archiveThread(id, true) }),
    ],
    [
      branch !== null && { label: "Copy branch name", onSelect: () => copyText(branch) },
      { label: "Copy agent id", onSelect: () => copyText(id) },
    ],
    [
      active && { label: "Stop", icon: Square, destructive: true, onSelect: () => void stopAgent(id) },
      isThread && { label: "Delete thread…", icon: Trash2, destructive: true, onSelect: () => requestDelete(id) },
    ],
  ];
}
