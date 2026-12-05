// External agents the user can mention, per project, and the replies streaming in from them
// (docs/external-agents.md). Streamed text isn't persisted: the engine sends it as `externalDelta`
// and the finished reply arrives as the `externalMessage` agent event.
import type { UnlistenFn } from "@tauri-apps/api/event";
import { useEffect, useMemo } from "react";
import { create } from "zustand";
import { asStringList } from "@/features/preferences/model";
import { usePreferences } from "@/features/preferences/store";
import { api, onEngineEvent } from "@/lib/api";
import type { ExternalAgentSummary, ProjectId } from "@/lib/protocol";
import { DISABLED_AGENTS_KEY, mentionable, withAgentEnabled, withEnabled } from "./agent-row";

interface ExternalState {
  /** By project id; "" for agents available everywhere. */
  agents: Record<string, ExternalAgentSummary[]>;
  /** The text so far of each reply still streaming, by message id. */
  live: Record<string, string>;
  load: (projectId: ProjectId | null) => Promise<void>;
}

const EMPTY: ExternalAgentSummary[] = [];

export const useExternal = create<ExternalState>((set) => ({
  agents: {},
  live: {},
  load: async (projectId) => {
    const agents = await api.externalAgents(projectId);
    set((s) => ({ agents: { ...s.agents, [projectId ?? ""]: agents } }));
  },
}));

/**
 * The external agents of `projectId`, turned-off ones included, loading them the first time.
 * `enabled` follows `externalAgents.disabled` as the preferences store has it, so toggles (from
 * Settings, the extension page or settings.json) show without a refetch.
 */
export function useExternalAgents(projectId: ProjectId | null): ExternalAgentSummary[] {
  const agents = useExternal((s) => s.agents[projectId ?? ""]);
  const disabled = usePreferences((s) => s.prefs?.values[DISABLED_AGENTS_KEY]);
  const loaded = agents !== undefined;
  useEffect(() => {
    if (!loaded) void useExternal.getState().load(projectId).catch(() => {});
  }, [loaded, projectId]);
  return useMemo(() => withEnabled(agents ?? EMPTY, disabled), [agents, disabled]);
}

/** The agents the composer can @-mention in `projectId`: the turned-on ones. */
export function useMentionableAgents(projectId: ProjectId | null): ExternalAgentSummary[] {
  const agents = useExternalAgents(projectId);
  return useMemo(() => mentionable(agents), [agents]);
}

/** Whether the agent with this participant id is turned on (true until settings load). */
export function useAgentEnabled(id: string): boolean {
  return usePreferences((s) => !asStringList(s.prefs?.values[DISABLED_AGENTS_KEY]).includes(id));
}

/** Turns an agent off or on through the preferences store; threads it's in keep their history. */
export async function setExternalAgentEnabled(id: string, enabled: boolean): Promise<void> {
  await usePreferences.getState().load();
  const { prefs, set } = usePreferences.getState();
  const disabled = asStringList(prefs?.values[DISABLED_AGENTS_KEY]);
  await set(DISABLED_AGENTS_KEY, withAgentEnabled(disabled, id, enabled));
}

/** The streamed text of a reply, while it streams. */
export function useLiveReply(messageId: string): string {
  return useExternal((s) => s.live[messageId] ?? "");
}

/** Follows streamed replies and reloads the agent lists when extensions change; call once at boot. */
export function followExternalAgents(): Promise<UnlistenFn> {
  return onEngineEvent((event) => {
    if (event.type === "externalDelta") {
      const { messageId, text, replace } = event;
      useExternal.setState((s) => ({ live: { ...s.live, [messageId]: replace ? text : (s.live[messageId] ?? "") + text } }));
    } else if (event.type === "extensionsChanged") {
      reloadExternalAgents();
    }
  });
}

/** Reload every list, e.g. after a token was saved. */
export function reloadExternalAgents(): void {
  const { agents, load } = useExternal.getState();
  for (const key of Object.keys(agents)) void load(key || null).catch(() => {});
}
