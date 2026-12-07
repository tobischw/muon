// What in a shared project is for you (docs/multiplayer/protocol.md §4.2, §8.4, §9.9): permission
// prompts you may answer, questions addressed to you, reminders your turns set, and threads you
// started or wrote in. Notifications, toasts, "Waiting on you" and the Dock badge all go by it.
// Outside shared projects everything is yours. Pure.
import type { AgentEvent, MemberId, ProjectId, QuestionRequest, Role, RunnerSummary } from "@/lib/protocol";
import type { AgentState, TranscriptItem } from "@/store/agents";
import type { SharedProject, SharedProjects } from "@/store/shared-projects";
import { atLeast, authorOf, computerOf, roleIn } from "./people";

/** Who you are in a shared project. */
export interface Viewer {
  /** Your member id where it runs; null on your own Mac, which you own. */
  you: MemberId | null;
  role: Role | null;
  project: SharedProject | undefined;
}

/** Who you are in `projectId`; null when nobody shares it, and everything in it is yours. */
export function viewerIn(projectId: ProjectId, runners: readonly RunnerSummary[], shared: SharedProjects): Viewer | null {
  const computer = computerOf(projectId, runners);
  if (!computer) return null;
  const project = shared[projectId];
  return { you: computer.mine ? null : (computer.runner.you?.id ?? null), role: roleIn(projectId, runners, project), project };
}

/** Whether `by` is you; absent, it's the host's own user. */
function isYou(viewer: Viewer, by: MemberId | undefined): boolean {
  return authorOf(by, viewer.you, viewer.project).kind === "you";
}

/** Who a thread is by: whoever started it, or for a scheduled one, whoever it runs for. */
function authorOfThread(thread: AgentState): MemberId | undefined {
  return thread.info.startedBy ?? thread.schedule?.payer;
}

type UserItem = Extract<TranscriptItem, { kind: "user" }>;

function isUserItem(item: TranscriptItem): item is UserItem {
  return item.kind === "user";
}

/** You started `thread` or wrote in it: its "done" is news to you. */
export function involvesYou(viewer: Viewer | null, thread: AgentState): boolean {
  if (!viewer) return true;
  return isYou(viewer, authorOfThread(thread)) || thread.transcript.some((item) => isUserItem(item) && isYou(viewer, item.by));
}

/** The thread's current turn is yours: you wrote the message that started it, or your Muon runs it. */
function yourTurn(viewer: Viewer, thread: AgentState): boolean {
  const started = thread.transcript.find((item) => isUserItem(item) && item.turn === thread.turn);
  const loop = thread.loops[thread.turn];
  return (started !== undefined && isUserItem(started) && isYou(viewer, started.by)) || (loop !== undefined && isYou(viewer, loop));
}

/**
 * Whether you may answer the permission prompts of `thread`'s agents: approvers may, but not for
 * their own turn unless the project allows it (`selfApprove`). The owner always may.
 */
export function mayApprove(viewer: Viewer | null, thread: AgentState): boolean {
  if (!viewer || viewer.role === "owner") return true;
  if (!atLeast(viewer.role, "approver")) return false;
  return viewer.project?.policy.selfApprove === true || !yourTurn(viewer, thread);
}

/** Whether a question is for you: addressed to you, or, addressed to nobody, in a thread you started. */
export function askedYou(viewer: Viewer | null, request: QuestionRequest, thread: AgentState): boolean {
  if (!viewer) return true;
  const to = request.to ?? [];
  return to.length > 0 ? to.some((id) => isYou(viewer, id)) : isYou(viewer, authorOfThread(thread));
}

/** Whether a reminder is yours: your turn set it (`setBy`). */
export function remindsYou(viewer: Viewer | null, setBy: MemberId | undefined): boolean {
  return !viewer || isYou(viewer, setBy);
}

/** The role that decides an agent's proposal that waits: adding an MCP server is an admin's call. */
function proposalRole(agent: AgentState): Role | null {
  for (let i = agent.transcript.length - 1; i >= 0; i--) {
    const item = agent.transcript[i];
    if (item.kind === "mcpServerProposal" && item.state === "pending") return "admin";
    if (item.kind === "scheduleProposal" && item.state === "pending") return "approver";
  }
  return null;
}

/** Whether `agent`, which waits, waits on you. `thread` is its thread (itself, for a thread). */
export function waitsOnYou(viewer: Viewer | null, agent: AgentState, thread: AgentState): boolean {
  if (!viewer) return true;
  if (agent.pendingQuestion) return askedYou(viewer, agent.pendingQuestion, thread);
  if (agent.pendingPermission) return mayApprove(viewer, thread);
  const decides = proposalRole(agent);
  return decides ? atLeast(viewer.role, decides) : involvesYou(viewer, thread);
}

/** Whether `event` of `agent` (in `thread`, both as they were before it) is news to you. */
export function isNewsForYou(viewer: Viewer | null, event: AgentEvent, agent: AgentState, thread: AgentState): boolean {
  if (!viewer) return true;
  switch (event.type) {
    case "permissionRequested":
      return mayApprove(viewer, thread);
    case "questionAsked":
      return askedYou(viewer, event.request, thread);
    case "scheduleProposed":
      return atLeast(viewer.role, "approver");
    case "mcpServerProposed":
      return atLeast(viewer.role, "admin");
    case "reminderFired":
      return remindsYou(viewer, agent.reminders.find((r) => r.id === event.reminderId)?.setBy);
    default:
      return involvesYou(viewer, thread);
  }
}
