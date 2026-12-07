// Hooks over the shared-project state: whose computer, who you are, your role.
import { useShallow } from "zustand/react/shallow";
import type { AgentId, ProjectId, Role } from "@/lib/protocol";
import { usePreferences } from "@/features/preferences/store";
import { useRunners } from "@/features/runners/store";
import { useAgents } from "@/store/agents-store";
import type { SharedProject } from "@/store/shared-projects";
import { offersSharing } from "./access";
import { viewerIn, type Viewer } from "./for-you";
import {
  approvalControls,
  authorOf,
  computerOf,
  hasSeveralAuthors,
  mayOpenTerminal,
  roleIn,
  type ApprovalControls,
  type Author,
  type Computer,
} from "./people";

const MULTIPLAYER_ENABLED = "multiplayer.enabled";

/** Shared projects are off until someone shares or joins: everything here hides while they are. */
export function useMultiplayerEnabled(): boolean {
  return usePreferences((s) => s.prefs?.values[MULTIPLAYER_ENABLED] === true);
}

/** Whether Share and Join are offered: always, unless an organization keeps shared projects off. */
export function useOffersSharing(): boolean {
  return usePreferences((s) => offersSharing(s.prefs));
}

/** The computer a shared project runs on; null for a project nobody shares. */
export function useComputer(projectId: ProjectId | null | undefined): Computer | null {
  return useRunners(useShallow((s) => (projectId ? computerOf(projectId, s.list) : null)));
}

export function useSharedProject(projectId: ProjectId | null | undefined): SharedProject | undefined {
  return useAgents((s) => (projectId ? s.shared[projectId] : undefined));
}

/** Your member id where the project runs; null on your own Mac. */
export function useYou(projectId: ProjectId | null | undefined): string | null {
  return useRunners((s) => (projectId ? (computerOf(projectId, s.list)?.runner.you?.id ?? null) : null));
}

/** Who you are in a shared project, for what's yours there (for-you.ts); null where nobody shares it. */
export function useViewer(projectId: ProjectId | null | undefined): Viewer | null {
  const shared = useAgents((s) => s.shared);
  return useRunners(useShallow((s) => (projectId ? viewerIn(projectId, s.list, shared) : null)));
}

export function useRole(projectId: ProjectId | null | undefined): Role | null {
  const project = useSharedProject(projectId);
  return useRunners((s) => (projectId ? roleIn(projectId, s.list, project) : null));
}

/** Whether another person wrote a message: it then sits on the left, like a chat with them. */
export function useWrittenByOthers(projectId: ProjectId, by: string | undefined): boolean {
  const enabled = useMultiplayerEnabled();
  const author = useAuthor(projectId, by);
  return enabled && author.kind === "person";
}

/** Who wrote something in a project, from this desktop's point of view. */
export function useAuthor(projectId: ProjectId, by: string | undefined): Author {
  const you = useYou(projectId);
  const project = useSharedProject(projectId);
  return authorOf(by, you, project);
}

/** Whether a thread's messages show who wrote them: once a second person has written in it. */
export function useShowsAuthors(agentId: AgentId): boolean {
  return useAgents((s) => {
    const agent = s.agents[agentId];
    return agent ? hasSeveralAuthors(agent.transcript) : false;
  });
}

/** Whether "New terminal" is offered in a project: see `mayOpenTerminal`. */
export function useMayOpenTerminal(projectId: ProjectId | null | undefined): boolean {
  const project = useSharedProject(projectId);
  return mayOpenTerminal(useComputer(projectId), useRole(projectId), project?.policy);
}

/** `useMayOpenTerminal` for menus and actions, which read the state when they run. */
export function mayOpenTerminalNow(projectId: ProjectId): boolean {
  const runners = useRunners.getState().list;
  const project = useAgents.getState().shared[projectId];
  return mayOpenTerminal(computerOf(projectId, runners), roleIn(projectId, runners, project), project?.policy);
}

const ALL_APPROVALS: ApprovalControls = { answer: true, always: true, autoAllow: true };

/** Which answers a permission prompt offers you; everything outside shared projects. */
export function useApprovalControls(projectId: ProjectId): ApprovalControls {
  const enabled = useMultiplayerEnabled();
  const computer = useComputer(projectId);
  const role = useRole(projectId);
  return enabled ? approvalControls(computer, role) : ALL_APPROVALS;
}
