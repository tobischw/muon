// Presence state on this desktop: what hosts say about who's here, and what this person is doing
// that their report is made from (the panel in focus, typing). docs/multiplayer/protocol.md §7.
import { create } from "zustand";
import type { AgentId, PresenceEntry, RunnerId } from "@/lib/protocol";
import type { PanelSpec } from "@/features/workspace/panels";
import { TYPING_MS } from "./presence-report";
import type { PresenceByRunner } from "./presence";

/** Each host's presence list, replaced whole as it changes. */
export const usePresence = create<PresenceByRunner>(() => ({}));

export function applyPresence(runner: RunnerId, entries: PresenceEntry[]): void {
  usePresence.setState({ [runner]: entries });
}

interface Activity {
  /** The panel in focus in each top-level tab. */
  panels: Record<string, PanelSpec>;
  /** The thread whose composer this person is typing in. */
  typing: AgentId | null;
}

export const useActivity = create<Activity>(() => ({ panels: {}, typing: null }));

/** A tab's focused panel changed. */
export function notePanel(tabId: string, panel: PanelSpec | null): void {
  useActivity.setState((s) => {
    const { [tabId]: _old, ...panels } = s.panels;
    return { panels: panel ? { ...panels, [tabId]: panel } : panels };
  });
}

let typingTimer: ReturnType<typeof setTimeout> | undefined;

/** A keystroke in a thread's composer: typing there until a pause, or until the draft is empty. */
export function noteTyping(threadId: AgentId, draft: string): void {
  clearTimeout(typingTimer);
  if (draft.trim() === "") {
    useActivity.setState({ typing: null });
    return;
  }
  useActivity.setState({ typing: threadId });
  typingTimer = setTimeout(() => useActivity.setState({ typing: null }), TYPING_MS);
}
