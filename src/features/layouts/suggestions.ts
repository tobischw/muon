// Layout suggestions as news: who made one, whether it still waits for you, whether it gets a
// toast, the toast's preview steps, and suggesting a layout to everyone in a shared project. Pure.
import type { AgentId, MemberId, ProjectId, Role } from "@/lib/protocol";
import type { LayoutItem } from "@/store/agents";
import type { SharedProject } from "@/store/shared-projects";
import { atLeast, authorName, authorOf } from "@/features/multiplayer/people";
import { offerKey } from "./offer";

/**
 * A suggestion that reaches this window later than this (Muon was closed, or a shared host was out
 * of reach) gets no toast: its line in the thread and the mark on the thread's row are enough.
 */
export const ANNOUNCE_WITHIN_MS = 10 * 60_000;

/** One toast per project: a newer suggestion takes the older one's place. */
export const toastId = (projectId: ProjectId) => `layout-suggestion:${projectId}`;

/** Whether you made it yourself, by suggesting it to everyone. */
export function isOwn(item: LayoutItem, you: MemberId | null, project: SharedProject | undefined): boolean {
  return item.person && authorOf(item.by, you, project).kind === "you";
}

/** Whether it still waits for you: someone else's, and neither applied nor passed on here. */
export function isPending(item: LayoutItem | null, handled: readonly string[], own: boolean): item is LayoutItem {
  return item !== null && !own && !handled.includes(offerKey(item));
}

/** Whether a suggestion that just arrived gets a toast: suggestions are on, it waits for you, and it's recent. */
export function announces(item: LayoutItem, context: { now: number; enabled: boolean; pending: boolean }): boolean {
  return context.enabled && context.pending && context.now - item.at <= ANNOUNCE_WITHIN_MS;
}

/** Who suggested it: the agent's thread by its title, or the person by name ("You" for yourself). */
export function suggesterName(item: LayoutItem, threadTitle: string, you: MemberId | null, project: SharedProject | undefined): string {
  return item.person ? authorName(authorOf(item.by, you, project)) : threadTitle;
}

/** The toast's first line: "Landing page suggests a layout: Website". */
export function suggestionHeadline(who: string, title: string): string {
  return `${who} suggests a layout: ${title}`;
}

/** The line in the thread: "Suggested a layout: Website" from its own agent, "Ana suggested a layout: Review" from a person. */
export function transcriptLine(item: LayoutItem, who: string): string {
  return item.person ? `${who} suggested a layout: ${item.suggestion.title}` : `Suggested a layout: ${item.suggestion.title}`;
}

// ---- The toast's steps -------------------------------------------------------------------------

/** Offered with Apply, Preview and Dismiss; previewing in a tab with Keep and Undo; or answered. */
export type ToastStep = { kind: "offered" } | { kind: "previewing"; tabId: string } | { kind: "answered" };

export type ToastAction = { type: "apply" } | { type: "dismiss" } | { type: "preview"; tabId: string } | { type: "keep" } | { type: "undo" } | { type: "handledElsewhere" };

export const OFFERED: ToastStep = { kind: "offered" };

/**
 * Apply and Dismiss answer an offer; Preview tries it in a tab, where Keep answers it and Undo
 * offers it again. Applied or passed on anywhere else (the thread's line, the panels menu), an
 * offer is answered too; a preview waits for Keep or Undo, since the tab shows it.
 */
export function nextStep(step: ToastStep, action: ToastAction): ToastStep {
  switch (step.kind) {
    case "offered":
      if (action.type === "preview") return { kind: "previewing", tabId: action.tabId };
      return action.type === "apply" || action.type === "dismiss" || action.type === "handledElsewhere" ? { kind: "answered" } : step;
    case "previewing":
      if (action.type === "keep") return { kind: "answered" };
      return action.type === "undo" ? OFFERED : step;
    case "answered":
      return step;
  }
}

// ---- Suggesting to everyone --------------------------------------------------------------------

/** Whether you may suggest layouts to the others: in a shared project, from the commenter role up (like a comment, no agent sees it). */
export function maySuggestToEveryone(role: Role | null): boolean {
  return atLeast(role, "commenter");
}

interface ThreadLike {
  info: { id: AgentId; rootId: AgentId; projectId: ProjectId; kind: string };
  archived: boolean;
  activeSince: number | null;
  endedAt: number | null;
  startedAt: number;
}

/** The thread a suggestion to everyone is recorded in: the one in focus, else the project's most recently active. */
export function shareThread(agents: Readonly<Record<AgentId, ThreadLike>>, projectId: ProjectId, focused: AgentId | null): AgentId | null {
  const root = focused ? agents[focused]?.info.rootId : undefined;
  if (root && agents[root]) return root;
  const recent = (a: ThreadLike) => a.activeSince ?? a.endedAt ?? a.startedAt;
  const threads = Object.values(agents).filter(
    (a) => a.info.projectId === projectId && !a.archived && (a.info.kind === "thread" || a.info.kind === "fork"),
  );
  threads.sort((a, b) => recent(b) - recent(a));
  return threads[0]?.info.id ?? null;
}
