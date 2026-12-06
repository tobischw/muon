// Presence state on this desktop: what hosts say about who's here and where people are in
// transcripts, and what this person is doing that their report is made from (the panel in focus,
// where their transcript is scrolled to, typing). docs/multiplayer/protocol.md §7.
import { create } from "zustand";
import type { AgentId, PresenceEntry, RunnerId } from "@/lib/protocol";
import type { PanelSpec } from "@/features/workspace/panels";
import { followHeard } from "./follow-store";
import { TYPING_MS, type TranscriptSpot } from "./presence-report";
import type { PresenceByRunner } from "./presence";
import { foldSpots, NO_SPOTS, type Spots } from "./transcript-spots";

/** Each host's presence list, replaced whole as it changes. */
export const usePresence = create<PresenceByRunner>(() => ({}));

/** Where people are in transcripts, kept after they go idle. */
export const useSpots = create<Spots>(() => NO_SPOTS);

export function applyPresence(runner: RunnerId, entries: PresenceEntry[]): void {
  usePresence.setState({ [runner]: entries });
  useSpots.setState(foldSpots(useSpots.getState(), runner, entries), true);
  followHeard(usePresence.getState(), useSpots.getState());
}

interface Activity {
  /** The panel in focus in each top-level tab. */
  panels: Record<string, PanelSpec>;
  /** The thread whose composer this person is typing in. */
  typing: AgentId | null;
  /** Where the transcript they last scrolled is, once it settled. */
  spot: TranscriptSpot | null;
}

export const useActivity = create<Activity>(() => ({ panels: {}, typing: null, spot: null }));

/** A transcript's view settled at the row from time `itemAt`. */
export function noteSpot(agentId: AgentId, itemAt: number): void {
  useActivity.setState({ spot: { agentId, itemAt } });
}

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
