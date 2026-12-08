// Folds shared hosts' project items (docs/multiplayer/protocol.md §12.5) into what the UI shows
// about each shared project: its name, policy, members and invites. Pure: no I/O, no clock.
import type { InviteSummary, MemberId, MemberInfo, ProjectEnvelope, ProjectId, ProjectPolicy } from "@/lib/protocol";

export interface SharedProject {
  id: ProjectId;
  name: string;
  policy: ProjectPolicy;
  /** Everyone in it now, by id. */
  members: Record<MemberId, MemberInfo>;
  /** People who left or were removed, so their messages still show who wrote them ("Ana (removed)"). */
  former: Record<MemberId, { member: MemberInfo; removed: boolean }>;
  /** Outstanding invites; only admins are sent these. */
  invites: InviteSummary[];
  /** A name the host gave itself since you joined: offered, never applied (protocol §2.6). */
  hostRenamedTo: string | null;
}

/** Shared projects by id. Project ids are unique across hosts; the hub refuses a host that reuses one. */
export type SharedProjects = Record<ProjectId, SharedProject>;

export const NO_SHARED_PROJECTS: SharedProjects = {};

export function applyProjectEvent(projects: SharedProjects, { projectId, event }: ProjectEnvelope): SharedProjects {
  if (event.type === "shared") {
    const known = projects[projectId];
    const project: SharedProject = known
      ? { ...known, name: event.name, policy: event.policy }
      : { id: projectId, name: event.name, policy: event.policy, members: {}, former: {}, invites: [], hostRenamedTo: null };
    return { ...projects, [projectId]: project };
  }
  const project = projects[projectId];
  if (!project) return projects;
  if (event.type === "unshared") {
    const { [projectId]: _gone, ...rest } = projects;
    return rest;
  }
  return { ...projects, [projectId]: applyToProject(project, event) };
}

export function applyProjectEvents(projects: SharedProjects, items: readonly ProjectEnvelope[]): SharedProjects {
  return items.reduce(applyProjectEvent, projects);
}

function applyToProject(project: SharedProject, event: ProjectEnvelope["event"]): SharedProject {
  switch (event.type) {
    case "memberJoined": {
      const { [event.member.id]: _back, ...former } = project.former;
      return { ...project, members: { ...project.members, [event.member.id]: event.member }, former };
    }
    case "memberLeft":
    case "memberRemoved": {
      const member = project.members[event.member];
      if (!member) return project;
      const { [event.member]: _gone, ...members } = project.members;
      const former = { ...project.former, [event.member]: { member, removed: event.type === "memberRemoved" } };
      return { ...project, members, former };
    }
    case "roleChanged": {
      const member = project.members[event.member];
      return member ? { ...project, members: { ...project.members, [event.member]: { ...member, role: event.role } } } : project;
    }
    case "policyChanged":
      return { ...project, policy: event.policy };
    case "inviteCreated":
      return { ...project, invites: [...project.invites.filter((i) => i.id !== event.invite.id), event.invite] };
    case "inviteRevoked":
      return { ...project, invites: project.invites.filter((i) => i.id !== event.invite) };
    case "hostRenamed":
      return { ...project, hostRenamedTo: event.name };
    case "avatarChanged": {
      const member = project.members[event.member];
      return member ? { ...project, members: { ...project.members, [event.member]: { ...member, avatar: event.avatar } } } : project;
    }
    case "deviceAdded":
    case "deviceRevoked":
    // A joined project's folders and schedules reach the sidebar as the hub's engine news.
    case "foldersChanged":
    case "recurringSchedulesChanged":
    case "shared":
    case "unshared":
      return project;
  }
}
