// Tells the user when an agent needs them or finishes, in-app and natively. In a shared project,
// only about what's theirs to answer or follow (multiplayer/for-you.ts).
import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";
import { toast } from "sonner";
import type { AgentId, Envelope, MemberId, ProjectId } from "@/lib/protocol";
import { isActive, type AgentsState } from "@/store/agents";
import { archiveThread } from "@/features/chat/actions";
import { firstQuestion } from "@/features/chat/items/questions";
import { openProjectOverview } from "@/features/project/actions";
import { contextProgress, count } from "@/features/project/context-progress";
import { isNewsForYou, remindsYou, viewerIn } from "@/features/multiplayer/for-you";
import { useRunners } from "@/features/runners/store";
import { openAgent, openPanel } from "@/features/workspace/open";
import { useTabs } from "@/features/workspace/tabs-store";
import { nativeNotificationsEnabled } from "@/features/preferences";
import { markSeen, seenAt, unannounced } from "@/features/schedule/missed-reminders";
import { isUnattended } from "@/features/problems/problems";
import { useAgents } from "@/store/agents-store";
import { DONE_TOAST_MS, useDone } from "./done-store";

type Kind = "needsYou" | "question" | "done" | "failed" | "started" | "reminder" | "problem";

interface Action {
  label: string;
  onClick: () => void;
}

export function notifyOnEvent(env: Envelope, before: AgentsState): void {
  const agent = before.agents[env.agentId];
  if (!agent) return;
  const { event } = env;
  // Asked only once there's something to tell: most events are streamed output.
  const forYou = () => {
    const viewer = viewerIn(agent.info.projectId, useRunners.getState().list, before.shared);
    return isNewsForYou(viewer, event, agent, before.agents[agent.info.rootId] ?? agent);
  };

  if (event.type === "archived") {
    if (event.archived && event.automatic && forYou()) queueAutoArchived(agent.info.projectId);
    return;
  }
  if (event.type === "reminderFired") {
    if (forYou()) notifyReminder(env.agentId, event.message, env.at);
    return;
  }
  // From a run nobody watches (a scheduled one), a report is how the user hears something's wrong.
  if (event.type === "problemReported") {
    const thread = before.agents[agent.info.rootId] ?? agent;
    if (isUnattended(thread) && forYou()) {
      notify("problem", `${thread.info.title} reported a problem`, event.report.summary, { label: "Open", onClick: () => openAgent(env.agentId) });
    }
    return;
  }

  let kind: Exclude<Kind, "reminder" | "problem"> | null = null;
  if (event.type === "permissionRequested" || event.type === "scheduleProposed" || event.type === "mcpServerProposed") kind = "needsYou";
  else if (event.type === "questionAsked") kind = "question";
  else if (event.type === "finished" && event.outcome.kind === "done") kind = "done";
  else if (event.type === "finished" && event.outcome.kind === "failed") kind = "failed";
  // A thread going idle after working means its turn is complete.
  else if (event.type === "status" && event.status === "idle" && isActive(agent.status)) kind = "done";
  // A scheduled thread's trigger was met: "Linter audit started" · "UI refactor finished".
  else if (event.type === "scheduleFired") kind = "started";
  if (!kind) return;
  // Subagents finishing is routine: their card in the thread shows it. Only their failures and
  // questions for the user are worth a toast.
  if (kind === "done" && agent.info.kind === "subagent") return;
  if (!forYou()) return;

  if (kind === "done" && agent.info.kind === "context") {
    const { filesRead } = contextProgress(agent);
    const detail = filesRead > 0 ? `${count(filesRead, "file")} read` : undefined;
    const headline = agent.info.updatesContext ? "Project context updated" : "Project context ready";
    notify(kind, headline, detail, { label: "View", onClick: () => openProjectOverview(agent.info.projectId) });
    return;
  }

  const detail =
    event.type === "permissionRequested"
      ? event.request.title
      : event.type === "questionAsked"
        ? firstQuestion(event.request)
        : event.type === "scheduleFired"
          ? event.reason
          : event.type === "scheduleProposed"
            ? `Schedule: ${event.proposal.title}`
            : event.type === "mcpServerProposed"
              ? `Add MCP server: ${event.proposal.name}`
              : undefined;
  // A thread that finished a turn can go straight to Done from here.
  const turnEnded = event.type === "status" && (agent.info.kind === "thread" || agent.info.kind === "fork") && !agent.archived;
  const moveToDone = turnEnded ? { label: "Move to Done", onClick: () => void archiveThread(env.agentId, true) } : undefined;
  const open = { label: kind === "question" ? "Answer" : "Open", onClick: () => openAgent(env.agentId) };
  notify(kind, HEADLINE[kind](agent.info.title), detail, open, moveToDone);
}

/** A reminder an agent set went off: its message, as the user asked for it. */
function notifyReminder(threadId: AgentId, message: string, at: number) {
  markSeen(at);
  notify("reminder", message, "Reminder", { label: "Open", onClick: () => openAgent(threadId) });
}

/** Reminders that went off before this window listened (due while Muon was closed): announced once, at boot. */
export function announceMissedReminders() {
  const state = useAgents.getState();
  const runners = useRunners.getState().list;
  const yours = (projectId: ProjectId, setBy: MemberId | undefined) => remindsYou(viewerIn(projectId, runners, state.shared), setBy);
  for (const { threadId, projectId, message, at, setBy } of unannounced(state, seenAt(), Date.now())) {
    if (yours(projectId, setBy)) notifyReminder(threadId, message, at);
    else markSeen(at);
  }
}

const HEADLINE: Record<Exclude<Kind, "reminder" | "problem">, (title: string) => string> = {
  needsYou: (t) => `${t} needs you`,
  question: (t) => `${t} has a question`,
  done: (t) => `${t} is done`,
  failed: (t) => `${t} failed`,
  started: (t) => `${t} started`,
};

function notify(kind: Kind, headline: string, detail: string | undefined, action: Action, cancel?: Action) {
  if (kind === "failed") toast.error(headline, { description: detail, action });
  else if (kind === "needsYou" || kind === "question" || kind === "problem") toast.warning(headline, { description: detail, action });
  else if (kind === "reminder") toast(headline, { description: detail, action });
  else toast.success(headline, { description: detail, action, cancel });

  if (!document.hasFocus() && nativeNotificationsEnabled()) void sendNative(headline, detail);
}

/** A system notification, if they're allowed; best-effort. */
export async function sendNative(title: string, body: string | undefined) {
  try {
    const granted = (await isPermissionGranted()) || (await requestPermission()) === "granted";
    if (granted) sendNotification({ title, body });
  } catch {
    // Native notifications are best-effort; the in-app toast already showed.
  }
}

// The engine archives idle threads in sweeps; one quiet toast covers each sweep.
const AUTO_ARCHIVE_SETTLE_MS = 1500;
let autoArchived: ProjectId[] = [];
let autoArchiveTimer: ReturnType<typeof setTimeout> | undefined;

function queueAutoArchived(projectId: ProjectId) {
  autoArchived.push(projectId);
  clearTimeout(autoArchiveTimer);
  autoArchiveTimer = setTimeout(() => {
    const projects = autoArchived;
    autoArchived = [];
    const n = projects.length;
    toast(`Moved ${n === 1 ? "1 idle thread" : `${n} idle threads`} to Done`, {
      duration: DONE_TOAST_MS,
      action: { label: "Show", onClick: () => showDone(projects.at(-1)!) },
    });
  }, AUTO_ARCHIVE_SETTLE_MS);
}

/** Expands the Done section in the project's threads panel. */
function showDone(projectId: ProjectId) {
  useDone.getState().setSectionOpen(true);
  useTabs.getState().openProject(projectId);
  openPanel({ kind: "threads" });
}
