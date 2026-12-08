// The title bar's presence stack for the active shared project, the way a shared doc shows who's
// in it (docs/multiplayer/ux.md §6): who's connected to its computer, active first, what each is
// looking at, and where clicking them goes. Pure: the caller passes the time.
import type { AgentId, MemberId, MemberInfo, PresencePlace, ProjectId, RunnerId } from "@/lib/protocol";
import type { PanelSpec } from "@/features/workspace/panels";
import { fileName } from "@/lib/path";
import { isActive, type PersonHere } from "./presence";

/** The title bar has room for this many avatars; the rest are "+N". */
export const STACK_MAX = 4;

/** Looking at this project now, at another project on its computer, or connected but idle. */
export type Whereabouts = "here" | "elsewhere" | "idle";

export interface StackPerson {
  member: MemberInfo;
  person: PersonHere;
  where: Whereabouts;
}

export interface Stack {
  shown: StackPerson[];
  more: number;
}

export interface StackInput {
  people: readonly PersonHere[];
  /** The project's members, by id. */
  members: Readonly<Record<MemberId, MemberInfo>>;
  projectId: ProjectId;
  /** The runner the project is on. */
  runner: RunnerId;
  /** Your member id there; null on your own Mac, where you're the owner. */
  you: MemberId | null;
  now: number;
}

/**
 * Everyone else connected to the project's computer who is in it: active people first, then the
 * most recently heard of, then by name. You're left out, as a shared doc leaves you out.
 */
export function presenceStack({ people, members, projectId, runner, you, now }: StackInput, max = STACK_MAX): Stack {
  const isYou = (member: MemberInfo) => (you ? member.id === you : member.role === "owner");
  const everyone = people.flatMap((person): StackPerson[] => {
    const member = members[person.member];
    if (person.runner !== runner || !member || isYou(member)) return [];
    const where: Whereabouts = !isActive(person, now) ? "idle" : person.view?.project === projectId ? "here" : "elsewhere";
    return [{ member, person, where }];
  });
  const here = (p: StackPerson) => Number(p.where === "here");
  everyone.sort((a, b) => here(b) - here(a) || b.person.at - a.person.at || a.member.label.localeCompare(b.member.label));
  return { shown: everyone.slice(0, max), more: Math.max(0, everyone.length - max) };
}

/** Their hover card's last line: what they're looking at here, else where they are. */
export function whereaboutsLine({ person, where }: StackPerson, threadTitle: (id: AgentId) => string | undefined): string {
  if (where === "elsewhere") return "In another project";
  return where === "here" ? placeLine(person.view, threadTitle) : "Idle";
}

/** What someone is looking at: "Viewing Fix login redirect · the diff". */
export function placeLine(view: PresencePlace | null, threadTitle: (id: AgentId) => string | undefined): string {
  if (!view) return "Idle";
  if (view.kind === "page") return "Viewing a page";
  if (view.kind === "project") return "Viewing the project";
  const title = view.thread ? threadTitle(view.thread) : undefined;
  const part = view.kind === "diff" ? "the diff" : view.kind === "file" ? (view.path ? fileName(view.path) : "a file") : null;
  if (title) return part ? `Viewing ${title} · ${part}` : `Viewing ${title}`;
  return part ? `Viewing ${part}` : "Viewing a thread";
}

/** Where clicking someone goes: their thread, and the panel they have open in it when it can be opened here. */
export interface PlaceTarget {
  thread: AgentId | null;
  panel: PanelSpec | null;
}

export function placeTarget(view: PresencePlace | null): PlaceTarget {
  const thread = view?.thread ?? null;
  if (!view || !thread) return { thread, panel: null };
  switch (view.kind) {
    case "diff":
      return { thread, panel: view.path ? { kind: "file", agentId: thread, path: view.path, view: "changes" } : { kind: "sourceControl", rootId: thread } };
    case "file":
      return { thread, panel: view.path ? { kind: "file", agentId: thread, path: view.path } : null };
    default:
      return { thread, panel: null };
  }
}

/** "2 devices" when someone is on more than one; nothing for one. */
export function devicesLine(person: PersonHere): string | null {
  return person.devices.length > 1 ? `${person.devices.length} devices` : null;
}

/** A shared project's tab mark, on hover: "Shared", "Shared · 2 others here". */
export function sharedTabLabel(others: number): string {
  if (others === 0) return "Shared";
  return `Shared · ${others === 1 ? "1 other" : `${others} others`} here`;
}
