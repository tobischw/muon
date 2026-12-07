// Who's who in a shared project, for the UI (docs/multiplayer/ux.md §2, §3, §7, §9, §10): whose
// computer a project runs on, who wrote a message, whose account ran a turn, and what each role may
// do. Pure.
import type { MemberId, MemberInfo, ProjectId, ProjectPolicy, Role, RunnerSummary } from "@/lib/protocol";
import type { AgentState, PausedTurn, TranscriptItem } from "@/store/agents";
import type { SharedProject } from "@/store/shared-projects";
import { isDown, THIS_MAC } from "@/features/runners/runners";

// ---- Whose computer --------------------------------------------------------------------------

/** The computer a shared project's agents work on. */
export interface Computer {
  name: string;
  /** This Mac hosts it. */
  mine: boolean;
  offline: boolean;
  runner: RunnerSummary;
}

/**
 * Where `projectId` runs, once it's shared: "This Mac" for a project you share, the host's name
 * (as you accepted it) for one shared with you. Null for a project nobody shares: one person
 * working alone sees nothing new.
 */
export function computerOf(projectId: ProjectId, runners: readonly RunnerSummary[]): Computer | null {
  const runner = runners.find((r) => r.projects?.some((p) => p.id === projectId));
  if (!runner) return null;
  return { name: runner.local ? THIS_MAC : runner.name, mine: runner.local, offline: !runner.local && isDown(runner), runner };
}

/** "Tobi's Mac · offline", or just the name. */
export function computerLabel(computer: Computer): string {
  return computer.offline ? `${computer.name} · offline` : computer.name;
}

/** The hover text of the computer indicator in a thread's header; a server adds that it's sandboxed when it says so. */
export function computerTooltip(computer: Computer): string {
  if (computer.mine) return "Agents in this thread run on this Mac. Others in the project can see it.";
  const where = `Agents in this thread run on ${computer.name}. Files, commands and tests run there, not on your computer.`;
  return computer.runner.sandboxed ? `${where} It runs in a sandbox.` : where;
}

/** Who you are where `projectId` runs: your member id on its host, or null on this Mac (its owner). */
export function youIn(projectId: ProjectId, runners: readonly RunnerSummary[]): MemberId | null {
  return computerOf(projectId, runners)?.runner.you?.id ?? null;
}

// ---- Who did it ------------------------------------------------------------------------------

export type Author = { kind: "you" } | { kind: "person"; member: MemberInfo; removed: boolean } | { kind: "unknown" };

/**
 * Who `by` is, seen from this desktop. `you` is your member id on the project's host, or null when
 * this Mac is the host. A missing `by` is the host's own user: you on your own Mac, its owner on
 * someone else's.
 */
export function authorOf(by: MemberId | undefined, you: MemberId | null, project: SharedProject | undefined): Author {
  const hostOwnUser = by === undefined;
  if ((hostOwnUser && you === null) || (by !== undefined && by === you)) return { kind: "you" };
  const id = hostOwnUser ? ownerOf(project)?.id : by;
  if (id === undefined || !project) return { kind: "unknown" };
  // The owner is a member too: your own Mac's events may carry its member id.
  if (you === null && project.members[id]?.role === "owner") return { kind: "you" };
  const member = project.members[id];
  if (member) return { kind: "person", member, removed: false };
  const former = project.former[id];
  return former ? { kind: "person", member: former.member, removed: former.removed } : { kind: "unknown" };
}

/** "You", "Ana", "Ana (removed)". The inviter's label wins over the name a person chose (protocol §2.2). */
export function authorName(author: Author): string {
  switch (author.kind) {
    case "you":
      return "You";
    case "person":
      return author.removed ? `${author.member.label} (removed)` : author.member.label;
    case "unknown":
      return "Someone";
  }
}

/** A person's color index, for their avatar and dot; null for you. */
export function authorColor(author: Author): number | null {
  return author.kind === "person" ? author.member.color : null;
}

function ownerOf(project: SharedProject | undefined): MemberInfo | undefined {
  return project && Object.values(project.members).find((m) => m.role === "owner");
}

/** Messages show who wrote them once a second person has written in the thread (ux §7). */
export function hasSeveralAuthors(transcript: readonly TranscriptItem[]): boolean {
  let first: MemberId | null | undefined;
  for (const item of transcript) {
    if (item.kind !== "user") continue;
    const by = item.by ?? null;
    if (first === undefined) first = by;
    else if (by !== first) return true;
  }
  return false;
}

/** Whose Muon ran `turn`, when that's someone else's: their avatar starts the turn (ux §7). */
export function ranElsewhere(agent: AgentState, turn: number, you: MemberId | null): MemberId | null {
  const loop = agent.loops[turn];
  return loop !== undefined && loop !== you ? loop : null;
}

/** "AL" for "Ana Lopes", "M" for "Mom". */
export function initials(name: string): string {
  const words = name.trim().split(/\s+/).filter(Boolean);
  return words
    .slice(0, 2)
    .map((w) => [...w][0]?.toUpperCase() ?? "")
    .join("");
}

// ---- Roles -----------------------------------------------------------------------------------

export const ROLE_LABEL: Record<Role, string> = {
  viewer: "Viewer",
  commenter: "Commenter",
  collaborator: "Collaborator",
  approver: "Approver",
  admin: "Admin",
  owner: "Owner",
};

/** What each role allows, in one line, for the share dialog (ux §3). */
export const ROLE_LINE: Record<Role, string> = {
  viewer: "Can see threads, diffs and files.",
  commenter: "Can also comment.",
  collaborator: "Can also message agents, on their own account. Commands run on this Mac.",
  approver: "Can also allow commands and merge.",
  admin: "Can also invite people and change settings.",
  owner: "Everything, on this Mac.",
};

/** The roles an invite can grant, least access first. Nobody is invited as an owner. */
export const INVITE_ROLES: readonly Role[] = ["viewer", "commenter", "collaborator", "approver", "admin"];

const RANK: Record<Role, number> = { viewer: 0, commenter: 1, collaborator: 2, approver: 3, admin: 4, owner: 5 };

export function atLeast(role: Role | null, needed: Role): boolean {
  return role !== null && RANK[role] >= RANK[needed];
}

/** Your role in a project: its owner on your own Mac, else what its host says. */
export function roleIn(projectId: ProjectId, runners: readonly RunnerSummary[], project: SharedProject | undefined): Role | null {
  const computer = computerOf(projectId, runners);
  if (!computer) return null;
  if (computer.mine) return "owner";
  const you = computer.runner.you?.id;
  return (you && project?.members[you]?.role) || computer.runner.you?.role || null;
}

/** What someone in `role` can do in the members panel (ux §10, protocol §4.1). */
export interface MemberControls {
  invite: boolean;
  /** The roles they may give others; empty when they can't change roles. */
  assignable: readonly Role[];
  remove: boolean;
}

export function memberControls(role: Role | null): MemberControls {
  if (!atLeast(role, "admin")) return { invite: false, assignable: [], remove: false };
  // Admins grant up to approver; only the owner makes admins.
  const assignable = INVITE_ROLES.filter((r) => role === "owner" || RANK[r] < RANK.admin);
  return { invite: true, assignable, remove: true };
}

/** Whether `actor` may change or remove `member`: never the owner, nor someone of their own rank unless they own the host. */
export function canManage(actor: Role | null, member: MemberInfo): boolean {
  if (member.role === "owner" || !atLeast(actor, "admin")) return false;
  return actor === "owner" || RANK[member.role] < RANK.admin;
}

// ---- Paused turns ----------------------------------------------------------------------------

export interface PausedActions {
  /** The person whose Muon ran it carries on. */
  resume: boolean;
  /** Anyone else who can send continues it on their own account. */
  takeOver: boolean;
  stop: boolean;
}

export function pausedActions(paused: PausedTurn, you: MemberId | null, role: Role | null): PausedActions {
  const yours = you !== null && paused.loop === you;
  const canSend = atLeast(role, "collaborator");
  return { resume: yours, takeOver: !yours && canSend, stop: canSend };
}

/** "Paused · Ana's Muon went offline at 14:02", for the paused turn's card (ux §9). */
export function pausedLine(paused: PausedTurn, who: string, time: string): string {
  switch (paused.reason) {
    case "loopGone":
      return `Paused · ${possessive(who)} Muon went offline at ${time}`;
    case "budget":
      return who === "You" ? "Paused · your limit for today is used up" : `Paused · ${possessive(who)} limit for today is used up`;
    case "left":
      return `Paused · ${who} left the project`;
  }
}

/** "Ana's", "your" for you. */
export function possessive(name: string): string {
  if (name === "You") return "Your";
  return name.endsWith("s") ? `${name}'` : `${name}'s`;
}

// ---- The composer ----------------------------------------------------------------------------

export interface SharedComposer {
  placeholder: string | null;
  /** Why sending is off, in one line; null when it's on. */
  blocked: string | null;
}

/**
 * The composer of a thread on someone else's computer (ux §2, §9, §14): it names the computer, and
 * it's off without a role that may send or without a provider, since your turns use your own keys.
 * Your own Mac's threads are as they always were.
 */
export function sharedComposer(computer: Computer | null, role: Role | null, hasProvider: boolean, projectName: string): SharedComposer {
  if (!computer || computer.mine) return { placeholder: null, blocked: null };
  const placeholder = `Message the agent on ${computer.name}`;
  if (!atLeast(role, "collaborator")) return { placeholder, blocked: `Needs the Collaborator role in ${projectName}.` };
  if (!hasProvider) return { placeholder, blocked: "Add a provider to message agents. Your turns use your own keys." };
  return { placeholder, blocked: null };
}

// ---- Terminals -------------------------------------------------------------------------------

/**
 * Whether you may open a terminal in a project (protocol §4.2 `shell`, §4.5): on your own Mac,
 * always. Elsewhere a terminal runs as the host's own account, so only its owner may, and admins
 * where the project's policy allows it on a sandboxed host.
 */
export function mayOpenTerminal(computer: Computer | null, role: Role | null, policy: ProjectPolicy | undefined): boolean {
  if (!computer || computer.mine) return true;
  const needed: Role = policy?.shell === "admin" && computer.runner.sandboxed ? "admin" : "owner";
  return atLeast(role, needed);
}

// ---- Approvals -------------------------------------------------------------------------------

/** What a permission prompt offers you in a shared project (ux §8): only approvers answer. */
export interface ApprovalControls {
  answer: boolean;
  /** "Always allow" writes the owner's rules: admins only. */
  always: boolean;
  /** Auto-allow loosens the thread for everyone: the owner's call. */
  autoAllow: boolean;
}

export function approvalControls(computer: Computer | null, role: Role | null): ApprovalControls {
  if (!computer || computer.mine) return { answer: true, always: true, autoAllow: true };
  return { answer: atLeast(role, "approver"), always: atLeast(role, "admin"), autoAllow: false };
}
