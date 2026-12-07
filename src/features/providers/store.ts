// Model providers as the engine reports them. Everything that changes a provider ends in
// refreshModels(), so Settings, the model pickers and onboarding stay in sync.
import { toast } from "sonner";
import { create } from "zustand";
import { reloadPreferencesSoon } from "@/features/preferences/store";
import { api, onEngineEvent } from "@/lib/api";
import { normalizeProvider } from "@/lib/normalize";
import type { ProviderSummary } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";

interface ProvidersStore {
  providers: ProviderSummary[];
  loaded: boolean;
  /** Why the last fetch failed, or null. */
  error: string | null;
  /** Loads once; later calls are no-ops. */
  load: () => Promise<void>;
  /** Re-reads the provider files from disk. */
  reload: () => Promise<void>;
  /** Saves (or, when empty, clears) a key; resolves false after a toast if the engine refuses. */
  setKey: (providerId: string, key: string) => Promise<boolean>;
  /** Sets (or, when empty, removes) the command that prints the key; false after a toast if refused. */
  setKeyCommand: (providerId: string, command: string) => Promise<boolean>;
  /** Installs a provider file. Rejects with the engine's message, for the editor to show inline. */
  install: (json: string) => Promise<ProviderSummary>;
  /** Removes a user file; resolves false after a toast if the engine refuses. */
  remove: (id: string) => Promise<boolean>;
}

function message(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

// Responses can arrive out of order; only the latest fetch is applied.
let latestRequest = 0;

async function fetchProviders(fetch: () => Promise<ProviderSummary[]>): Promise<void> {
  const request = ++latestRequest;
  try {
    const providers = await fetch();
    if (request === latestRequest) useProviders.setState({ providers, loaded: true, error: null });
  } catch (err) {
    if (request === latestRequest) useProviders.setState({ loaded: true, error: message(err) });
  }
}

/**
 * Refetches providers, models and settings. Call it whenever provider lists may have changed:
 * after a key change, install or reload, and when the engine reports refreshed model lists.
 */
export async function refreshModels(): Promise<void> {
  await Promise.all([fetchProviders(api.providers), refreshWorkspaceModels()]);
}

/**
 * Follows the engine's model-list changes (keys, installs, live lists arriving) without refetching:
 * the event carries the new lists. Resolves to the unlisten function.
 */
export function followModelChanges(): Promise<() => void> {
  return onEngineEvent((event) => {
    if (event.type !== "modelsChanged") return;
    // A change is news to any fetch still in flight; drop its stale result.
    latestRequest++;
    useProviders.setState({ providers: event.providers.map(normalizeProvider), loaded: true, error: null });
    useWorkspace.setState({ models: event.models });
  });
}

async function refreshWorkspaceModels(): Promise<void> {
  try {
    await useWorkspace.getState().refreshModels();
  } catch (err) {
    toast.error("Couldn't refresh the model list", { description: message(err) });
  }
}

export const useProviders = create<ProvidersStore>()((_, get) => ({
  providers: [],
  loaded: false,
  error: null,

  load: async () => {
    if (get().loaded) return;
    await fetchProviders(api.providers);
  },

  reload: async () => {
    // Models are read after the reload, so they reflect the files on disk too.
    await fetchProviders(api.reloadProviders);
    await refreshWorkspaceModels();
  },

  setKey: async (providerId, key) => {
    try {
      await api.setProviderKey(providerId, key);
    } catch (err) {
      toast.error(key ? "Couldn't save the key" : "Couldn't clear the key", { description: message(err) });
      return false;
    }
    await refreshModels();
    return true;
  },

  setKeyCommand: async (providerId, command) => {
    try {
      await api.setKeyCommand(providerId, command);
    } catch (err) {
      toast.error(command.trim() ? "Couldn't save the command" : "Couldn't remove the command", { description: message(err) });
      return false;
    }
    // The command is a setting: Settings' own copy changes too.
    reloadPreferencesSoon();
    await refreshModels();
    return true;
  },

  install: async (json) => {
    const installed = await api.installProvider(json);
    await refreshModels();
    return installed;
  },

  remove: async (id) => {
    try {
      await api.removeProvider(id);
    } catch (err) {
      toast.error("Couldn't remove the provider", { description: message(err) });
      return false;
    }
    await refreshModels();
    return true;
  },
}));
