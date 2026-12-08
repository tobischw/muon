// What a thread's branch against the project's (`MergeState`) calls for, and how it's said. Pure.
// Merge asks the thread's agent to get the branch ready; Muon merges once that turn ends cleanly.
import type { MergeRequestEnd, MergeState, ProjectId, Role } from "@/lib/protocol";
import { atLeast } from "@/features/multiplayer/people";
import type { AgentState, MergeRequestState } from "@/store/agents";

/** `threads.whenFinished`: offer to merge, or don't ask. Merging is always the user's click. */
export const WHEN_FINISHED_KEY = "threads.whenFinished";
export type WhenFinished = "ask" | "never";

/** `threads.mergeReminderHours`: how long a finished thread sits unmerged before a reminder; 0 is off. */
export const REMINDER_HOURS_KEY = "threads.mergeReminderHours";

/** Anything but "never" asks, including the retired "merge" (automatic merging). */
export function readWhenFinished(value: unknown): WhenFinished {
  return value === "never" ? "never" : "ask";
}

/** Whether you may merge (and update) in a project: always in your own, as an approver in a shared one. */
export function canMergeAs(role: Role | null): boolean {
  return role === null || atLeast(role, "approver");
}

const isThread = (agent: AgentState) => agent.info.kind === "thread" || agent.info.kind === "fork";

/** The thread's branch has commits the project's branch doesn't. */
export function isUnmerged(agent: AgentState): boolean {
  return isThread(agent) && (agent.merge?.ahead ?? 0) > 0;
}

/** Done working for now: idle, not in Done, nothing queued. */
export function isFinished(agent: AgentState): boolean {
  return isThread(agent) && agent.status === "idle" && !agent.archived && agent.queued.length === 0;
}

const plural = (n: number, noun: string) => `${n} ${noun}${n === 1 ? "" : "s"}`;

/** "3 commits not on main", "Uncommitted changes not on main". */
export function unmergedLine(merge: MergeState): string {
  if (merge.ahead === 0) return `Uncommitted changes not on ${merge.target}`;
  const commits = plural(merge.ahead, "commit");
  return merge.uncommitted ? `${commits} and uncommitted changes not on ${merge.target}` : `${commits} not on ${merge.target}`;
}

/** "Conflicts with main in 2 files". */
export function conflictsLine(merge: MergeState): string {
  return `Conflicts with ${merge.target} in ${plural(merge.conflicts ?? 0, "file")}`;
}

/** "main has 2 new commits". */
export function behindLine(merge: MergeState): string {
  return `${merge.target} has ${merge.behind === 1 ? "1 new commit" : `${merge.behind} new commits`}`;
}

/** What the bar above a thread's composer offers. */
export type MergePrompt =
  /** Merge (or commit, then merge) and Review changes: the agent gets it ready, then Muon merges. */
  | { kind: "merge"; line: string; commitFirst: boolean }
  /** A merge you asked for, while the agent prepares it. `cancel`: you may call it off. */
  | { kind: "preparing"; line: string; cancel: boolean }
  /**
   * The agent's turn ended and it wasn't ready, so nothing merged. `again`: ask the agent again;
   * `anyway`: Muon can merge what's committed, which conflicts rule out.
   */
  | { kind: "left"; line: string; again: boolean; anyway: boolean }
  /** A shared project where you can't merge: an approver will. */
  | { kind: "waiting"; line: string }
  /** Nothing to merge, but the project's branch moved on: Update. */
  | { kind: "update"; line: string };

export const PREPARING_LINE = "Preparing the merge…";

/**
 * The thread's merge request the bar is about: one being prepared, or one that ended unmerged, until
 * the user writes to the thread again. Null otherwise.
 */
export function shownRequest(agent: AgentState): MergeRequestState | null {
  const request = agent.mergeRequest;
  if (!request || request.kind === "pending") return request;
  if (request.end.kind !== "left") return null;
  return lastUserSeq(agent) > request.seq ? null : request;
}

function lastUserSeq(agent: AgentState): number {
  for (let i = agent.transcript.length - 1; i >= 0; i--) {
    const item = agent.transcript[i];
    if (item.kind === "user") return Number(item.key);
  }
  return 0;
}

/**
 * The prompt for a thread, or null, for someone with `role` in its project (null: your own). A merge
 * being prepared shows while the agent works; the rest only once it's finished. Unmerged work comes
 * first (unless the user chose not to be asked); a thread with nothing to merge is offered the
 * project branch's new commits.
 */
export function mergePrompt(agent: AgentState, role: Role | null, whenFinished: WhenFinished): MergePrompt | null {
  const canMerge = canMergeAs(role);
  const request = shownRequest(agent);
  if (request?.kind === "pending") return { kind: "preparing", line: PREPARING_LINE, cancel: canMerge };
  const merge = agent.merge;
  if (!merge || !isFinished(agent)) return null;
  const left = request?.kind === "ended" ? leftPrompt(merge, request.end, canMerge) : null;
  if (left) return left;
  const unmerged = merge.ahead > 0 || merge.uncommitted;
  if (unmerged && whenFinished !== "never") {
    if (!canMerge) return { kind: "waiting", line: unmergedLine(merge) };
    const line = (merge.conflicts ?? 0) > 0 ? conflictsLine(merge) : unmergedLine(merge);
    return { kind: "merge", line, commitFirst: merge.uncommitted };
  }
  if (merge.behind > 0 && canMerge) return { kind: "update", line: behindLine(merge) };
  return null;
}

/** What's left after a merge request's turn ended unmerged, or null once nothing is (or nothing's left to merge). */
function leftPrompt(merge: MergeState, end: MergeRequestEnd, canMerge: boolean): MergePrompt | null {
  if (end.kind !== "left" || (merge.ahead === 0 && !merge.uncommitted)) return null;
  const conflicts = merge.conflicts ?? 0;
  const line = leftLine(merge, end);
  if (line === null) return null;
  return { kind: "left", line, again: canMerge, anyway: canMerge && conflicts === 0 && merge.ahead > 0 };
}

/** "Still conflicts with main in 2 files", "Not ready: the tests fail", "Uncommitted changes left", "Couldn't merge: …". */
export function leftLine(merge: MergeState, end: Extract<MergeRequestEnd, { kind: "left" }>): string | null {
  const conflicts = merge.conflicts ?? 0;
  if (conflicts > 0) return `Still conflicts with ${merge.target} in ${plural(conflicts, "file")}`;
  if (end.notReady !== undefined) return end.notReady ? `Not ready: ${end.notReady}` : "Not ready";
  if (merge.uncommitted) return "Uncommitted changes left";
  if (end.error !== undefined) return `Couldn't merge: ${end.error}`;
  return null;
}

/** A button on the bar. */
export type BarAction = "merge" | "commitAndMerge" | "cancel" | "askAgain" | "mergeAnyway" | "update" | "review" | "notYet";

export const BAR_LABELS: Record<BarAction, string> = {
  merge: "Merge",
  commitAndMerge: "Commit and merge",
  cancel: "Cancel",
  askAgain: "Ask again",
  mergeAnyway: "Merge anyway",
  update: "Update",
  review: "Review changes",
  notYet: "Not yet",
};

/** The bar's buttons in order: what to do about it (if anything is yours to do), Review changes, Not yet. */
export function barActions(prompt: MergePrompt): BarAction[] {
  if (prompt.kind === "preparing") return prompt.cancel ? ["cancel"] : [];
  const review: BarAction[] = prompt.kind === "update" ? [] : ["review"];
  return [...mainActions(prompt), ...review, "notYet"];
}

function mainActions(prompt: Exclude<MergePrompt, { kind: "preparing" }>): BarAction[] {
  switch (prompt.kind) {
    case "merge":
      return [prompt.commitFirst ? "commitAndMerge" : "merge"];
    case "left":
      return [...(prompt.again ? (["askAgain"] as const) : []), ...(prompt.anyway ? (["mergeAnyway"] as const) : [])];
    case "update":
      return ["update"];
    case "waiting":
      return [];
  }
}

/** Whether a merge request that ended after `afterSeq` came to a merge: null while none has. */
export function requestEndedAfter(agent: AgentState | undefined, afterSeq: number): boolean | null {
  if (!agent) return false;
  const request = agent.mergeRequest;
  if (request?.kind !== "ended" || request.seq <= afterSeq) return null;
  return request.end.kind === "merged";
}

/** Which bar shows above the composer: a merge (asked for or to offer) first, then "Done with this thread?", then Update. */
export function shownBar(prompt: MergePrompt | null, asksIfDone: boolean): "merge" | "done" | "update" | null {
  if (prompt && prompt.kind !== "update") return "merge";
  if (asksIfDone) return "done";
  return prompt ? "update" : null;
}

/** Identifies a prompt's situation: "Not yet" holds until any of it changes. */
export function promptKey(merge: MergeState): string {
  return [merge.target, merge.head, merge.ahead, merge.behind, merge.uncommitted, merge.conflicts ?? "?"].join(":");
}

/**
 * Whether moving a thread to Done asks "Merge first?": it has commits to merge, you can merge, no merge
 * is being prepared, and it wasn't asked for them yet.
 */
export function asksMergeFirst(agent: AgentState, canMerge: boolean, whenFinished: WhenFinished, askedFor: string | undefined): boolean {
  const preparing = agent.mergeRequest?.kind === "pending";
  return whenFinished !== "never" && canMerge && isUnmerged(agent) && !preparing && askedFor !== agent.merge?.head;
}

/** What "Merge first?" says about a thread: what isn't merged, whether it would conflict, and that Done keeps it. */
export function mergeFirstText(title: string, merge: MergeState): string {
  const line = unmergedLine(merge);
  const conflicts = merge.conflicts ?? 0;
  const conflict = conflicts > 0 ? ` Merging it would conflict in ${plural(conflicts, "file")}.` : "";
  return `“${title}” has ${line.charAt(0).toLowerCase()}${line.slice(1)}.${conflict} Its branch stays either way.`;
}

/** What "Merge into main?" (an extension's `muon.mergeThread`) offers for a thread. */
export interface MergeAsk {
  heading: string;
  line: string;
  /** Merge is offered: there's work to merge. */
  canMerge: boolean;
  commitFirst: boolean;
}

export function mergeAsk(title: string, merge: MergeState | null): MergeAsk {
  const nothing = (line: string): MergeAsk => ({ heading: "Nothing to merge", line, canMerge: false, commitFirst: false });
  if (!merge) return nothing(`“${title}” has no branch to merge.`);
  if (merge.ahead === 0 && !merge.uncommitted) return nothing(`Everything in “${title}” is on ${merge.target}.`);
  const heading = `Merge into ${merge.target}?`;
  const conflicts = (merge.conflicts ?? 0) > 0 ? ` ${conflictsLine(merge)}.` : "";
  const line = `“${title}”: ${unmergedLine(merge)}.${conflicts} Its agent gets it ready first.`;
  return { heading, line, canMerge: true, commitFirst: merge.uncommitted };
}

/** What deleting a thread with unmerged commits loses, said before it happens. */
export function lostCommitsLine(merge: MergeState): string {
  const these = merge.ahead === 1 ? "Its 1 commit that isn't" : `Its ${merge.ahead} commits that aren't`;
  return `${these} on ${merge.target} will be lost.`;
}

/** "1 finished thread isn't merged into main", for a project's Git panel. */
export function unmergedThreadsLine(count: number, target: string): string {
  return count === 1 ? `1 finished thread isn't merged into ${target}` : `${count} finished threads aren't merged into ${target}`;
}

/** Threads that are finished (or in Done) with commits the project's branch doesn't have. */
export function unmergedFinished(threads: readonly AgentState[]): AgentState[] {
  return threads.filter((t) => isUnmerged(t) && (t.archived || t.status === "idle"));
}

/** A project's threads at a glance, for its Git panel: plain values, so a store selector can compare them. */
export interface MergeSummary {
  /** Finished threads with unmerged commits. */
  unmerged: number;
  /** The branch they'd merge into; empty when no thread has been compared yet. */
  target: string;
  /** Threads Update can bring up to date. */
  updatable: number;
}

export function mergeSummary(agents: readonly AgentState[], projectId: ProjectId): MergeSummary {
  const threads = projectThreads(agents, projectId);
  return {
    unmerged: unmergedFinished(threads).length,
    target: threads.find((t) => t.merge)?.merge?.target ?? "",
    updatable: updatable(threads).length,
  };
}

/** A project's threads (not their subagents). */
export function projectThreads(agents: readonly AgentState[], projectId: ProjectId): AgentState[] {
  return agents.filter((a) => a.info.projectId === projectId && a.info.id === a.info.rootId && isThread(a));
}

/** Threads Update can ask to catch up: finished and behind. Their agents resolve any conflicts. */
export function updatable(threads: readonly AgentState[]): AgentState[] {
  return threads.filter((t) => isFinished(t) && (t.merge?.behind ?? 0) > 0);
}
