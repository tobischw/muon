// Who's here in shared projects and where they're looking (docs/multiplayer/protocol.md §7, ux.md §6),
// from each host's presence list. Pure: the caller passes the time.
import type { AgentId, DeviceId, MemberId, MemberInfo, PresenceEntry, PresencePlace, ProjectId, RunnerId } from "@/lib/protocol";
import { fileName } from "@/lib/path";
import type { SharedProject } from "@/store/shared-projects";

/** Presence fades after this long without news (ux §6); hosts drop a silent device after as long. */
export const IDLE_MS = 30_000;

/** Each host's presence entries, by runner. */
export type PresenceByRunner = Record<RunnerId, PresenceEntry[]>;

/** One person on one host, their devices put together. */
export interface PersonHere {
  member: MemberId;
  runner: RunnerId;
  /** The most recent view any of their devices reported; null while all of them are idle. */
  view: PresencePlace | null;
  /** The thread whose composer they're typing in, on any device. */
  typing: AgentId | null;
  /** When the view (or, without one, any device) was last heard of. */
  at: number;
  devices: DeviceId[];
}

/** Everyone the hosts say is here, one entry per person and host: the most recent view wins. */
export function peopleHere(byRunner: PresenceByRunner): PersonHere[] {
  const people: PersonHere[] = [];
  for (const [runner, entries] of Object.entries(byRunner)) {
    const byMember = new Map<MemberId, PresenceEntry[]>();
    for (const entry of entries) byMember.set(entry.member, [...(byMember.get(entry.member) ?? []), entry]);
    for (const [member, devices] of byMember) {
      const newest = [...devices].sort((a, b) => b.at - a.at);
      const viewing = newest.find((e) => e.view);
      people.push({
        member,
        runner,
        view: viewing?.view ?? null,
        typing: newest.find((e) => e.typing)?.typing ?? null,
        at: (viewing ?? newest[0]).at,
        devices: newest.map((e) => e.device),
      });
    }
  }
  return people;
}

/** Looking at something, and heard of in the last 30 seconds; anyone else has faded (ux §6). */
export function isActive(person: PersonHere, now: number): boolean {
  return person.view !== null && now - person.at < IDLE_MS;
}

/** The active people in a project, or in one of its threads. */
export function lookingAt(people: readonly PersonHere[], now: number, where: { project: ProjectId; thread?: AgentId }): PersonHere[] {
  return people.filter((p) => isActive(p, now) && p.view?.project === where.project && (where.thread === undefined || p.view.thread === where.thread));
}

export interface PersonShown {
  person: PersonHere;
  member: MemberInfo;
}

/** The active people in a shared project, or one of its threads, who are its members; nobody before it's shared. */
export function membersLookingAt(
  people: readonly PersonHere[],
  now: number,
  project: SharedProject | undefined,
  where: { project: ProjectId; thread?: AgentId },
): PersonShown[] {
  if (!project) return [];
  return lookingAt(people, now, where).flatMap((person) => {
    const member = project.members[person.member];
    return member ? [{ person, member }] : [];
  });
}

/** How many people are in a project now: the "2 here" of its tab (ux §2, §6). */
export function hereCount(people: readonly PersonHere[], now: number, project: ProjectId): number {
  return new Set(lookingAt(people, now, { project }).map((p) => p.member)).size;
}

/** "2 here": you and the others, shown only while someone else is (ux §2, §6). */
export function hereLabel(others: number): string | null {
  return others > 0 ? `${others + 1} here` : null;
}

/** Everyone connected to a host, faded or not: who can see a project you share. */
export function connectedTo(people: readonly PersonHere[], runner: RunnerId): number {
  return new Set(people.filter((p) => p.runner === runner).map((p) => p.member)).size;
}

/** The avatars a row has room for, and how many more there are (`+2`). */
export function avatarRow<T>(people: readonly T[], max = 3): { shown: T[]; more: number } {
  return { shown: people.slice(0, max), more: Math.max(0, people.length - max) };
}

/** "Ana is typing", "Ana and Sam are typing": never more than one line (ux §6). Null for nobody. */
export function typingLine(names: readonly string[]): string | null {
  switch (names.length) {
    case 0:
      return null;
    case 1:
      return `${names[0]} is typing`;
    case 2:
      return `${names[0]} and ${names[1]} are typing`;
    case 3:
      return `${names[0]}, ${names[1]} and ${names[2]} are typing`;
    default:
      return `${names[0]}, ${names[1]} and ${names.length - 2} others are typing`;
  }
}

/** What someone is looking at, for their hover card: "Viewing the diff". */
export function viewingLine(view: PresencePlace | null, threadTitle: (id: AgentId) => string | undefined): string {
  if (!view) return "Idle";
  switch (view.kind) {
    case "diff":
      return "Viewing the diff";
    case "file":
      return view.path ? `Viewing ${fileName(view.path)}` : "Viewing a file";
    case "page":
      return "Viewing a page";
    case "thread": {
      const title = view.thread ? threadTitle(view.thread) : undefined;
      return title ? `Viewing ${title}` : "Viewing a thread";
    }
    case "project":
      return "Viewing the project";
  }
}

export type MemberStatus = "online" | "idle" | "offline";

/**
 * Where a member stands, for the members panel (ux §10): online while they look at something,
 * idle while connected otherwise (by presence, or `listedOnline` from the host's member list),
 * offline when neither.
 */
export function memberStatus(person: PersonHere | undefined, listedOnline: boolean, now: number): MemberStatus {
  if (person && isActive(person, now)) return "online";
  return person || listedOnline ? "idle" : "offline";
}

/** A member's line in the members panel: what they're viewing in this project, else how they stand. */
export function statusLine(status: MemberStatus, view: PresencePlace | null, project: ProjectId, threadTitle: (id: AgentId) => string | undefined): string {
  switch (status) {
    case "online":
      return view?.project === project ? viewingLine(view, threadTitle) : "Online";
    case "idle":
      return "Idle";
    case "offline":
      return "Offline";
  }
}

/** A member's devices: the ones here now first, then the rest the host listed (for admins). */
export function memberDevices(present: readonly DeviceId[], listed: readonly DeviceId[]): { device: DeviceId; here: boolean }[] {
  const rest = listed.filter((d) => !present.includes(d));
  return [...present.map((device) => ({ device, here: true })), ...rest.map((device) => ({ device, here: false }))];
}
