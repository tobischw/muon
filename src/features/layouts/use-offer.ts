// The layout offer of a project tab's dock, kept current as agents suggest, the dock changes and
// the user passes.
import { useEffect, useMemo, useState } from "react";
import type { DockviewApi, DockviewGroupPanel } from "dockview-react";
import { useShallow } from "zustand/react/shallow";
import { useExtensions } from "@/features/extensions/store";
import { useSharedProject, useYou } from "@/features/multiplayer/use-people";
import { useSetting } from "@/features/preferences/store";
import { mountedDocks } from "@/features/workspace/dock-registry";
import { useTabs } from "@/features/workspace/tabs-store";
import { useAgents } from "@/store/agents-store";
import { isUntouched, offerGroup } from "./apply";
import { useHandledKeys } from "./handled-store";
import { pickOffer, suggestionsFor, type LayoutOffer } from "./offer";
import { isOwn } from "./suggestions";

/** Declared in preferences.rs; the engine reads it too, to offer agents `suggest_layout`. */
export const SUGGESTIONS_SETTING = "workspace.layoutSuggestions";

export function useLayoutOffer(api: DockviewApi | null, tabId: string | null): LayoutOffer | null {
  const enabled = useSetting<boolean>(SUGGESTIONS_SETTING, true);
  const projectId = useTabs((s) => {
    const tab = s.tabs.find((t) => t.id === tabId);
    return tab?.kind === "project" ? tab.projectId : null;
  });
  const focused = useTabs((s) => (tabId ? (s.activeAgent[tabId] ?? null) : null));
  const suggestions = useAgents(useShallow((s) => suggestionsFor(s.agents, projectId, focused)));
  // Contributions are fetched for the project in front, which is the one whose menu opens.
  const contributions = useExtensions((s) => (s.projectId === projectId ? s.contributions : null));
  const handled = useHandledKeys(projectId);
  const untouched = useDockValue(api, isUntouched, false);
  const you = useYou(projectId);
  const project = useSharedProject(projectId);
  return useMemo(() => {
    if (!enabled || !projectId || !contributions) return null;
    return pickOffer({
      suggestions: suggestions.filter((item) => !isOwn(item, you, project)),
      detected: contributions.layoutSuggestions,
      profiles: contributions.layoutProfiles,
      handled: new Set(handled),
      untouched,
    });
  }, [enabled, projectId, contributions, suggestions, handled, untouched, you, project]);
}

/**
 * What a group's panels button knows about layouts: the dock's tab while it's the one on screen,
 * and the offer, on the one group that carries it (`offerGroup`).
 */
export function useGroupOffer(api: DockviewApi, group: DockviewGroupPanel): { tabId: string | null; offer: LayoutOffer | null } {
  const activeTab = useTabs((s) => s.activeTabId);
  // Docks kept behind other tabs are registered; the one on screen may not be yet, mid-mount.
  const registered = activeTab ? mountedDocks().get(activeTab) : undefined;
  const tabId = activeTab && (registered === api || registered === undefined) ? activeTab : null;
  const host = useDockValue(api, (dock) => offerGroup(dock) === group, false);
  const offer = useLayoutOffer(host ? api : null, host ? tabId : null);
  return { tabId: host ? tabId : null, offer: host ? offer : null };
}

/** `read(api)`, read again whenever the dock's layout or active panel changes. */
export function useDockValue<T>(api: DockviewApi | null, read: (api: DockviewApi) => T, fallback: T): T {
  const [value, setValue] = useState(() => (api ? read(api) : fallback));
  useEffect(() => {
    if (!api) return;
    const update = () => setValue(read(api));
    update();
    const subscriptions = [api.onDidLayoutChange(update), api.onDidActivePanelChange(update)];
    return () => subscriptions.forEach((s) => s.dispose());
    // `read` is a module function: a new closure each render needn't re-subscribe.
  }, [api]);
  return value;
}
