// What the activity bar renders: its icons in the user's order, the dock's sidebar state, badges.
import { useEffect, useMemo, useState } from "react";
import type { DockviewApi } from "dockview-react";
import { useExtensions } from "@/features/extensions/store";
import { useExtensionHost } from "@/features/extensions/host";
import { useCurrentRequests } from "@/features/multiplayer/use-join-requests";
import { useSignInServers } from "@/features/multiplayer/use-team-sign-in";
import { useViewer } from "@/features/multiplayer/use-people";
import { agentsWaitingOnYou } from "@/features/agents/needs-you";
import { isRunning, selectProcesses } from "@/features/processes/processes";
import { useLoad } from "@/hooks/use-load";
import { useNow } from "@/hooks/use-now";
import { api } from "@/lib/api";
import type { ProjectId } from "@/lib/protocol";
import { selectRunningCount } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { useWorktreeVersion } from "@/store/disk-changes-store";
import { justFinished } from "../tab-badges";
import { useActiveThreadId } from "../use-active-thread";
import { NO_SIDEBAR, type SidebarState } from "./click";
import { useActivityOrder } from "./order-store";
import { readSidebar } from "./sidebar-group";
import { barItems, defaultViews, extensionBadges, orderItems, viewBadges, type BarItem, type ViewBadge } from "./views";

/** The bar's icons: the sidebar's panels and the default views not open anywhere, in the user's order. */
export function useBarItems(state: SidebarState): BarItem[] {
  const contributed = useExtensions((s) => s.contributions?.panels);
  const order = useActivityOrder((s) => s.order);
  const team = useSignInServers().length > 0;
  const defaults = useMemo(() => defaultViews(contributed ?? [], team), [contributed, team]);
  return useMemo(() => orderItems(barItems(defaults, state.panels), order), [defaults, state.panels, order]);
}

/** The sidebar as the dock has it, following drags, clicks and tab switches. */
export function useSidebarState(dock: DockviewApi | null): SidebarState {
  const [state, setState] = useState(NO_SIDEBAR);
  useEffect(() => {
    if (!dock) return;
    const update = () => setState(readSidebar(dock));
    update();
    // Hiding or showing a group is a layout change too.
    const subscriptions = [dock.onDidLayoutChange(update), dock.onDidActivePanelChange(update)];
    return () => subscriptions.forEach((s) => s.dispose());
  }, [dock]);
  return state;
}

export function useViewBadges(projectId: ProjectId): Record<string, ViewBadge> {
  const threadId = useActiveThreadId();
  const viewer = useViewer(projectId);
  const waiting = useAgents((s) => agentsWaitingOnYou(s, projectId, viewer).length);
  // Rechecked every half minute, so a finished thread's badge goes once it's no longer new.
  const now = useNow(true, 30_000);
  const finished = useAgents((s) => justFinished(s, projectId, now));
  const working = useAgents((s) => selectRunningCount(s, projectId));
  const running = useAgents((s) => selectProcesses(s, { threadId, projectId }).filter(isRunning).length);
  const version = useWorktreeVersion(threadId);
  const changes = useLoad(threadId, () => api.listChanges(threadId!), version);
  const changed = threadId && changes.status === "ready" ? changes.data.length : 0;
  // Every request: the Multiplayer panel lists them all, this project's first.
  const joining = useCurrentRequests().length;
  const contributed = useExtensions((s) => s.contributions?.panels);
  const counts = useExtensionHost((s) => s.badges);
  return useMemo(
    () => ({ ...extensionBadges(counts, contributed ?? []), ...viewBadges({ waiting, finished, working, changed, running, joining }) }),
    [waiting, finished, working, changed, running, joining, counts, contributed],
  );
}
