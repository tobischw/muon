// The one extensions store: the installed list, the UI contributions and the marketplace sources,
// kept current by the engine's events. Everything is fetched for one project at a time: the
// active project tab's, or the last one when a global tab (Settings, Extensions) is in front.
import { toast } from "sonner";
import { create } from "zustand";
import { api, onEngineEvent } from "@/lib/api";
import type { EngineEvent, ExtensionList, InstallPhase, MarketplaceSourceSummary, ProjectId, UiContributions } from "@/lib/protocol";
import { reloadPreferencesSoon } from "@/features/preferences/store";
import { projectOf, useTabs } from "@/features/workspace/tabs-store";
import { applyRuntimeSetup, type RuntimeSetup } from "./runtime-setup";

export interface InstallProgress {
  planId: string;
  phase: InstallPhase;
  received: number;
  total: number;
  error: string | null;
}

interface ExtensionsStore {
  /** The project the list and contributions were fetched for. */
  projectId: ProjectId | null;
  list: ExtensionList | null;
  contributions: UiContributions | null;
  sources: MarketplaceSourceSummary[];
  /** Installs under way, by extension id. */
  installs: Record<string, InstallProgress>;
  /** Managed runtimes (uv) being set up, by the extension that needs them. */
  runtimeSetups: Record<string, RuntimeSetup>;
  /** Why the last fetch failed, or null. */
  error: string | null;
}

export const useExtensions = create<ExtensionsStore>(() => ({
  projectId: null,
  list: null,
  contributions: null,
  sources: [],
  installs: {},
  runtimeSetups: {},
  error: null,
}));

export function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

// Responses can arrive out of order; only the latest fetch is applied.
let latestRefresh = 0;
let latestPromise: Promise<void> = Promise.resolve();

/**
 * Refetches the installed list and the contributions for the current project. Resolves once the
 * store holds a fetch at least this new, so callers can read the result (an install's toast looks
 * for the themes it brought).
 */
export function refreshExtensions(): Promise<void> {
  latestPromise = fetchExtensions(++latestRefresh);
  return latestPromise;
}

async function fetchExtensions(request: number): Promise<void> {
  const { projectId } = useExtensions.getState();
  const [list, contributions] = await Promise.allSettled([api.extensions(projectId), api.extensionContributions(projectId)]);
  // A newer refresh started meanwhile (often the engine's event racing a command's response):
  // its result is the one to wait for.
  if (request !== latestRefresh) return latestPromise;
  useExtensions.setState((s) => ({
    list: list.status === "fulfilled" ? list.value : s.list,
    contributions: contributions.status === "fulfilled" ? contributions.value : s.contributions,
    error: list.status === "rejected" ? errorMessage(list.reason) : null,
  }));
}

export async function refreshSources(): Promise<void> {
  try {
    useExtensions.setState({ sources: await api.marketplaces() });
  } catch {
    // Sources stay as they were; the Marketplace list shows its own error.
  }
}

/** Follows the project in front, so overrides and contributions match it. */
function setProject(projectId: ProjectId | null): void {
  if (projectId === useExtensions.getState().projectId) return;
  useExtensions.setState({ projectId });
  void refreshExtensions();
}

function onEvent(event: EngineEvent): void {
  switch (event.type) {
    case "extensionsChanged":
      void refreshExtensions();
      // Extension settings and the theme settings' options come with the settings.
      reloadPreferencesSoon();
      return;
    case "extensionInstallProgress":
      trackProgress(event);
      return;
    case "extensionProblem": {
      void refreshExtensions();
      const name = displayName(event.id);
      // One toast per extension, replaced rather than stacked when a contribution keeps failing.
      toast.error(`${name} has a problem`, { id: `extension-problem:${event.id}`, description: event.message });
      return;
    }
    case "runtimeSetup":
      useExtensions.setState((s) => ({ runtimeSetups: applyRuntimeSetup(s.runtimeSetups, event) }));
      // A finished setup clears its problem; a failed one is recorded as one.
      if (event.phase !== "downloading") void refreshExtensions();
      return;
    case "marketplacesChanged":
      useExtensions.setState({ sources: event.sources });
      return;
    default:
      return;
  }
}

function trackProgress(event: Extract<EngineEvent, { type: "extensionInstallProgress" }>): void {
  useExtensions.setState((s) => {
    const id = Object.keys(s.installs).find((key) => s.installs[key].planId === event.planId);
    if (!id) return s;
    const { planId, phase, received, total, error } = event;
    return { installs: { ...s.installs, [id]: { planId, phase, received, total, error } } };
  });
}

/** An installed extension's name, or its id when it isn't known (yet). */
function displayName(id: string): string {
  return useExtensions.getState().list?.extensions.find((e) => e.id === id)?.displayName ?? id;
}

/**
 * Loads extensions and follows engine events and the active project. Mount once at the app root;
 * resolves to the function that stops following.
 */
export async function followExtensions(): Promise<() => void> {
  const projectInFront = () => {
    const { tabs, activeTabId } = useTabs.getState();
    return projectOf(tabs.find((t) => t.id === activeTabId));
  };
  // Global tabs belong to no project; keep the last one so "this project" still means something.
  const stopTabs = useTabs.subscribe(() => {
    const projectId = projectInFront();
    if (projectId) setProject(projectId);
  });
  useExtensions.setState({ projectId: projectInFront() });
  const unlisten = await onEngineEvent(onEvent);
  void refreshExtensions();
  void refreshSources();
  return () => {
    stopTabs();
    unlisten();
  };
}
