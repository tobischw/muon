// What this person reports about where they're looking (docs/multiplayer/protocol.md §7): the
// project, thread and panel in front of them, the row their transcript is scrolled to, and the
// thread they're typing in. Pure.
import type { AgentId, PresencePlace, ProjectId } from "@/lib/protocol";
import type { PanelSpec } from "@/features/workspace/panels";

/** Changes are sent at most this often: hosts take 10 a second per device. */
export const REPORT_DEBOUNCE_MS = 100;
/** Sent again this often, focused or not, so hosts (which drop a device silent for 30 s) keep it. */
export const HEARTBEAT_MS = 20_000;
/** Typing stops counting this long after the last keystroke. */
export const TYPING_MS = 4_000;

/** Where this person is, as the report is made from it. */
export interface Looking {
  /** The active tab's project, when it's shared. */
  project: ProjectId | null;
  /** The thread selected in that tab (its root). */
  thread: AgentId | null;
  /** The panel in focus there. */
  panel: PanelSpec | null;
  /** A thread's root, from any of its agents. */
  rootOf: (agentId: AgentId) => AgentId;
  /** Where the transcript they last scrolled is. */
  spot: TranscriptSpot | null;
}

/** A transcript's place: the agent it's of, and the time of the row at the middle of its view. */
export interface TranscriptSpot {
  agentId: AgentId;
  itemAt: number;
}

export interface Report {
  view: PresencePlace | null;
  /** Where their transcript is scrolled to, while they look at its thread. */
  focus: PresencePlace | null;
  typing: AgentId | null;
}

export const IDLE: Report = { view: null, focus: null, typing: null };

/** The view to report: the panel in focus when it shows a diff, a file or a page, else the thread, else the project. */
export function presenceView({ project, thread, panel, rootOf }: Looking): PresencePlace | null {
  if (project === null) return null;
  const place = (kind: PresencePlace["kind"], at: { thread?: AgentId | null; path?: string }): PresencePlace => ({
    kind,
    project,
    ...(at.thread ? { thread: at.thread } : {}),
    ...(at.path ? { path: at.path } : {}),
    selection: [],
  });
  switch (panel?.kind) {
    case "diff":
      return place("diff", { thread: rootOf(panel.agentId), path: panel.path });
    case "sourceControl":
      return place("diff", { thread: panel.rootId ?? thread });
    case "file":
      return place(panel.view === "changes" ? "diff" : "file", { thread: rootOf(panel.agentId), path: panel.path });
    case "browser":
      return place("page", { path: panel.url ? pagePath(panel.url) : undefined });
    case "agent":
      return place("thread", { thread: rootOf(panel.agentId) });
    default:
      return thread ? place("thread", { thread }) : place("project", {});
  }
}

/** A page's URL path, without its query or fragment (§7). */
export function pagePath(url: string): string | undefined {
  try {
    return new URL(url).pathname;
  } catch {
    return undefined;
  }
}

/** The transcript place to report: the spot of a transcript of the thread in view. */
export function transcriptFocus(view: PresencePlace | null, spot: TranscriptSpot | null, rootOf: (agentId: AgentId) => AgentId): PresencePlace | null {
  if (view?.kind !== "thread" || !spot || rootOf(spot.agentId) !== view.thread) return null;
  return { kind: "thread", project: view.project, thread: spot.agentId, selection: [], itemAt: spot.itemAt };
}

/** The report: nothing while the window is unfocused (idle), and focus and typing only where the view is. */
export function presenceReport(looking: Looking, focused: boolean, typing: AgentId | null): Report {
  const view = focused ? presenceView(looking) : null;
  return { view, focus: transcriptFocus(view, looking.spot, looking.rootOf), typing: view && typing === view.thread ? typing : null };
}

export function sameReport(a: Report, b: Report): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}
