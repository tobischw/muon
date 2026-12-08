// What a thread's branch against the project's (`MergeState`) calls for, and how it's said. Pure.
import type { MergeOutcome, MergeState, ProjectId, Role } from "@/lib/protocol";
import { atLeast } from "@/features/multiplayer/people";
import type { AgentState } from "@/store/agents";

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

/** Whether you may ask a thread's agent something, conflicts included: as a collaborator or up. */
export function canSendAs(role: Role | null): boolean {
  return role === null || atLeast(role, "collaborator");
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
  return conflictsWith(merge.target, merge.conflicts ?? 0);
}

function conflictsWith(target: string, files: number): string {
  return `Conflicts with ${target} in ${plural(files, "file")}`;
}

/** "The agent couldn't resolve conflicts with main in 2 files": it was asked and finished with them still there. */
export function unresolvedLine(merge: MergeState): string {
  return `The agent couldn't resolve conflicts with ${merge.target} in ${plural(merge.conflicts ?? 0, "file")}`;
}

/** "main has 2 new commits". */
export function behindLine(merge: MergeState): string {
  return `${merge.target} has ${merge.behind === 1 ? "1 new commit" : `${merge.behind} new commits`}`;
}

/** What the bar above a finished thread's composer offers. */
export type MergePrompt =
  /** Merge (or commit, then merge) and Review changes. */
  | { kind: "merge"; line: string; commitFirst: boolean }
  /**
   * Merging would conflict. Muon usually asked the agent already, and the thread worked on it; the bar
   * shows when that's off, or when the agent couldn't. `ask`: you may ask it (again) yourself.
   */
  | { kind: "conflicts"; line: string; ask: boolean }
  /** A shared project where you can't merge: an approver will. */
  | { kind: "waiting"; line: string }
  /** Nothing to merge, but the project's branch moved on: Update. */
  | { kind: "update"; line: string };

/**
 * The prompt for a thread, or null, for someone with `role` in its project (null: your own).
 * Unmerged work comes first (unless the user chose not to be asked); a thread with nothing to merge
 * is offered the project branch's new commits.
 */
export function mergePrompt(agent: AgentState, role: Role | null, whenFinished: WhenFinished): MergePrompt | null {
  const merge = agent.merge;
  if (!merge || !isFinished(agent)) return null;
  const canMerge = canMergeAs(role);
  const unmerged = merge.ahead > 0 || merge.uncommitted;
  if (unmerged && whenFinished !== "never") {
    if ((merge.conflicts ?? 0) > 0) {
      const line = merge.unresolved ? unresolvedLine(merge) : conflictsLine(merge);
      return { kind: "conflicts", line, ask: canSendAs(role) };
    }
    if (!canMerge) return { kind: "waiting", line: unmergedLine(merge) };
    return { kind: "merge", line: unmergedLine(merge), commitFirst: merge.uncommitted };
  }
  if (merge.behind > 0 && !merge.uncommitted && canMerge) return { kind: "update", line: behindLine(merge) };
  return null;
}

/** A button on the bar. */
export type BarAction = "merge" | "commitAndMerge" | "askAgent" | "update" | "review" | "notYet";

export const BAR_LABELS: Record<BarAction, string> = {
  merge: "Merge",
  commitAndMerge: "Commit and merge",
  askAgent: "Ask the agent to fix",
  update: "Update",
  review: "Review changes",
  notYet: "Not yet",
};

/** The bar's buttons in order: what to do about it (if anything is yours to do), Review changes, Not yet. */
export function barActions(prompt: MergePrompt): BarAction[] {
  const review: BarAction[] = prompt.kind === "update" ? [] : ["review"];
  return [...mainAction(prompt), ...review, "notYet"];
}

function mainAction(prompt: MergePrompt): BarAction[] {
  switch (prompt.kind) {
    case "merge":
      return [prompt.commitFirst ? "commitAndMerge" : "merge"];
    case "conflicts":
      return prompt.ask ? ["askAgent"] : [];
    case "update":
      return ["update"];
    case "waiting":
      return [];
  }
}

type ConflictsOutcome = Extract<MergeOutcome, { kind: "conflicts" }>;

/** What a Merge or Update that ran into conflicts says: they went to the agent, or they're there. */
export function conflictsNotice({ target, conflicts, asked }: ConflictsOutcome): { title: string; description?: string } {
  const title = conflictsWith(target, conflicts);
  return asked ? { title, description: "Asked the agent to resolve them." } : { title };
}

/** "Update all threads" that ran into conflicts: "2 threads conflict with main". */
export function conflictedThreadsLine(count: number, target: string): string {
  return count === 1 ? `1 thread conflicts with ${target}` : `${count} threads conflict with ${target}`;
}

/** Which bar shows above the composer: unmerged work first, then "Done with this thread?", then Update. */
export function shownBar(prompt: MergePrompt | null, asksIfDone: boolean): "merge" | "done" | "update" | null {
  if (prompt && prompt.kind !== "update") return "merge";
  if (asksIfDone) return "done";
  return prompt ? "update" : null;
}

/** Identifies a prompt's situation: "Not yet" holds until any of it changes. */
export function promptKey(merge: MergeState): string {
  return [merge.target, merge.head, merge.ahead, merge.behind, merge.uncommitted, merge.conflicts ?? "?"].join(":");
}

/** Whether moving a thread to Done asks "Merge first?": it has commits to merge, you can merge, and it wasn't asked for them yet. */
export function asksMergeFirst(agent: AgentState, canMerge: boolean, whenFinished: WhenFinished, askedFor: string | undefined): boolean {
  return whenFinished !== "never" && canMerge && isUnmerged(agent) && askedFor !== agent.merge?.head;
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
  /** Merge is offered: there's work to merge and it wouldn't conflict. */
  canMerge: boolean;
  commitFirst: boolean;
}

export function mergeAsk(title: string, merge: MergeState | null): MergeAsk {
  const nothing = (line: string): MergeAsk => ({ heading: "Nothing to merge", line, canMerge: false, commitFirst: false });
  if (!merge) return nothing(`“${title}” has no branch to merge.`);
  if (merge.ahead === 0 && !merge.uncommitted) return nothing(`Everything in “${title}” is on ${merge.target}.`);
  const heading = `Merge into ${merge.target}?`;
  if ((merge.conflicts ?? 0) > 0) {
    return { heading, line: `${conflictsLine(merge)}. Ask its agent to resolve them first.`, canMerge: false, commitFirst: false };
  }
  return { heading, line: `“${title}”: ${unmergedLine(merge)}.`, canMerge: true, commitFirst: merge.uncommitted };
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

/** Threads Update can bring up to date without asking anyone: finished, behind, clean and conflict-free. */
export function updatable(threads: readonly AgentState[]): AgentState[] {
  return threads.filter((t) => {
    const merge = t.merge;
    return merge !== null && isFinished(t) && merge.behind > 0 && !merge.uncommitted && (merge.conflicts ?? 1) === 0;
  });
}
