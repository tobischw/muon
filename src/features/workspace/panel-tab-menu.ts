// Right-click menu of a dock tab.
import type { IDockviewPanelHeaderProps } from "dockview-react";
import { AppWindow, Columns2, Maximize2, Minimize2, Pin, PinOff, Rows2, SquareArrowDownLeft, SquareArrowOutUpRight, Trash2 } from "lucide-react";
import { requestDeleteArtifact } from "@/features/artifacts/delete";
import { pinThread } from "@/features/chat/actions";
import { discardItem, fileChatItems } from "@/features/file-chat/menu";
import { popOutDockPanel } from "@/features/popout/main-window";
import { moveToMain } from "@/features/popout/popout-window";
import { canPopOut } from "@/features/popout/popouts";
import { isMainWindow } from "@/features/popout/window-mode";
import type { MenuGroup } from "@/lib/menu";
import { useAgents } from "@/store/agents-store";
import { extensionMenuGroup, isSharedProject } from "@/features/extensions/contributions/menu-items";
import { tabTarget } from "@/features/extensions/contributions/menus";
import { toggleFocusMode } from "./focus-mode";
import { detachDockPanel } from "./open";
import type { PanelParams } from "./panels";
import { isPinnedPanel, setTabPinned } from "./pinned-tabs";

/** Pins or unpins a tab; a thread's tab takes the thread along, so it's pinned in the sidebar too. */
function pinTab(panel: IDockviewPanelHeaderProps["api"], params: PanelParams, pinned: boolean): void {
  setTabPinned(panel, params, pinned);
  if (params.kind !== "agent") return;
  const agent = useAgents.getState().agents[params.agentId];
  if (agent && agent.info.kind !== "subagent" && agent.info.kind !== "context" && agent.pinned !== pinned) {
    void pinThread(params.agentId, pinned);
  }
}

/** Extension items for the tab, with the thread and file it shows. */
function extensionTabItems(params: PanelParams): MenuGroup {
  const agentId = "agentId" in params && typeof params.agentId === "string" ? params.agentId : null;
  const agent = agentId ? (useAgents.getState().agents[agentId] ?? null) : null;
  const path = "path" in params && typeof params.path === "string" ? params.path : null;
  const projectId = agent?.info.projectId ?? ("projectId" in params && typeof params.projectId === "string" ? params.projectId : null);
  return extensionMenuGroup("tab", tabTarget(params.kind, agent, path, projectId !== null && isSharedProject(projectId)));
}

export function panelTabMenu(panel: IDockviewPanelHeaderProps["api"], params: PanelParams): MenuGroup[] {
  const others = panel.group.panels.filter((p) => p.id !== panel.id);
  // A group's only panel can't be split off from it.
  const alone = others.length === 0;
  const unpinnedOthers = others.filter((p) => !isPinnedPanel(p));
  return [
    [
      { label: "Close", onSelect: () => panel.close() },
      // Like a browser's, it spares pinned tabs.
      { label: "Close others", disabled: unpinnedOthers.length === 0, onSelect: () => unpinnedOthers.forEach((p) => p.api.close()) },
    ],
    [
      params.preview && { label: "Keep open", onSelect: () => panel.updateParameters({ ...params, preview: false }) },
      params.pinned
        ? { label: "Unpin tab", icon: PinOff, onSelect: () => pinTab(panel, params, false) }
        : { label: "Pin tab", icon: Pin, onSelect: () => pinTab(panel, params, true) },
    ],
    [
      panel.isMaximized()
        ? { label: "Exit focus mode", icon: Minimize2, onSelect: () => toggleFocusMode(panel) }
        : { label: "Focus mode", icon: Maximize2, onSelect: () => toggleFocusMode(panel) },
      { label: "Split right", icon: Columns2, disabled: alone, onSelect: () => panel.moveTo({ group: panel.group, position: "right" }) },
      { label: "Split down", icon: Rows2, disabled: alone, onSelect: () => panel.moveTo({ group: panel.group, position: "bottom" }) },
      { label: "Move to new tab", icon: AppWindow, onSelect: () => detachDockPanel(panel.id) },
      isMainWindow()
        ? canPopOut(params) && { label: "Open in new window", icon: SquareArrowOutUpRight, onSelect: () => popOutDockPanel(panel.id) }
        : { label: "Move to main window", icon: SquareArrowDownLeft, onSelect: () => moveToMain(panel.id) },
    ],
    params.kind === "file" ? fileChatItems(params.agentId, params.path) : [],
    extensionTabItems(params),
    params.kind === "file" ? discardItem(params.agentId, params.path, false) : [],
    [
      params.kind === "artifact" && {
        label: "Delete artifact…",
        icon: Trash2,
        destructive: true,
        onSelect: () => requestDeleteArtifact(params.agentId, params.path),
      },
    ],
  ];
}
