// Turns an agent's transcript into the marks drawn on its sideline rail. Pure.
import type { AgentId, AgentStatus, PermissionDecision } from "@/lib/protocol";
import { isActive, type TranscriptItem } from "@/store/agents";
import { isScreenshotCall, screenshotTarget } from "../items/media/screenshots";
import { TASKS_TOOL } from "@/features/tasks/tasks";
import { isShownAsWidget } from "@/features/widgets/item";
import { compactionLabel } from "../items/compaction";
import { answerText, firstQuestion, isAskUserCall } from "../items/questions";
import { callTitle } from "../items/tool-title";
import { isCollapseCall, type StepGroup, type TranscriptEntry } from "../tidy/groups";
import { isScheduleCall } from "@/features/schedule/schedule";
import { problemLine } from "@/features/problems/problems";

export type MarkerKind =
  | "turn"
  | "tool"
  | "screenshot"
  | "subagent"
  | "permission"
  | "question"
  | "widget"
  | "task"
  /** A closed group of folded steps. */
  | "folded"
  | "checkpoint"
  | "compaction"
  /** A problem the agent reported with its task or environment. */
  | "problem"
  | "end";

/** `running` and `waiting` pulse; `failed` and `done` color the mark; `neutral` stays muted. */
export type MarkerTone = "neutral" | "running" | "waiting" | "failed" | "done";

export interface SidelineMarker {
  /** The transcript item's key, used to measure and scroll to it. */
  key: string;
  kind: MarkerKind;
  tone: MarkerTone;
  title: string;
  detail: string | null;
  at: number;
  /** How long it took, once known: tool calls and finished turns. */
  durationMs: number | null;
  /** Turn number of a user message. */
  turn: number | null;
  /** The agent a subagent call spawned, and its palette index once it exists. */
  childId: AgentId | null;
  color: number | null;
  /** The image a screenshot step saved, for a preview. */
  image: string | null;
}

export interface ChildSummary {
  title: string;
  color: number;
  status: AgentStatus;
}

export interface MarkerContext {
  /** Whether the transcript's agent is running; unanswered tool calls only run while it does. */
  active: boolean;
  pendingPermissionId: string | null;
  child: (id: AgentId) => ChildSummary | undefined;
  /** Titles of tasks finished at a transcript item, by its key. */
  completedTasks?: ReadonlyMap<string, string>;
}

export function deriveMarkers(items: readonly TranscriptItem[], ctx: MarkerContext): SidelineMarker[] {
  return items.flatMap((item) => {
    const marker = markerOf(item, ctx);
    return marker ? [marker] : [];
  });
}

/** Markers for a transcript with folded groups: a closed group is one mark, an open one shows its steps. */
export function deriveEntryMarkers(
  entries: readonly TranscriptEntry[],
  isOpen: (groupKey: string) => boolean,
  ctx: MarkerContext,
): SidelineMarker[] {
  return entries.flatMap((entry) => {
    if (entry.kind === "item") return deriveMarkers([entry.item], ctx);
    return isOpen(entry.group.key) ? deriveMarkers(entry.group.items, ctx) : [foldedMarker(entry.group)];
  });
}

function foldedMarker(group: StepGroup): SidelineMarker {
  const first = group.items[0];
  const end = Math.max(...group.items.map((i) => (i.kind === "tool" && i.finishedAt !== null ? i.finishedAt : i.at)));
  return {
    key: group.key,
    at: first.at,
    kind: "folded",
    tone: "neutral",
    title: group.label,
    // A repeat group's label already counts its steps; its targets say more.
    detail: group.detail ?? `${group.steps} ${group.steps === 1 ? "step" : "steps"}`,
    durationMs: end - first.at,
    turn: null,
    childId: null,
    color: null,
    image: null,
  };
}

type Fields = Pick<SidelineMarker, "kind" | "title"> & Partial<Omit<SidelineMarker, "key" | "at" | "kind" | "title">>;

function markerOf(item: TranscriptItem, ctx: MarkerContext): SidelineMarker | null {
  const fields = fieldsOf(item, ctx);
  if (!fields) return null;
  return { key: item.key, at: item.at, tone: "neutral", detail: null, durationMs: null, turn: null, childId: null, color: null, image: null, ...fields };
}

function fieldsOf(item: TranscriptItem, ctx: MarkerContext): Fields | null {
  switch (item.kind) {
    case "user":
      return { kind: "turn", title: firstLine(item.text), turn: item.turn };
    case "tool": {
      // Its question, widget or folded group carries the mark.
      if (isAskUserCall(item.call) || isShownAsWidget(item) || isCollapseCall(item.call) || isScheduleCall(item.call)) return null;
      const durationMs = item.finishedAt != null ? item.finishedAt - item.at : null;
      const finished = item.call.name === TASKS_TOOL ? ctx.completedTasks?.get(item.key) : undefined;
      if (finished) return { kind: "task", title: finished, detail: "Done", tone: "done" };
      const childId = item.call.childAgentId;
      if (childId) {
        const child = ctx.child(childId);
        return {
          kind: "subagent",
          title: child?.title || item.call.title,
          tone: child ? childTone(child.status) : "neutral",
          childId,
          color: child?.color ?? null,
          durationMs,
        };
      }
      const tone: MarkerTone = item.result ? (item.result.ok ? "neutral" : "failed") : ctx.active ? "running" : "neutral";
      if (isScreenshotCall(item.call)) {
        const image = item.result?.ok ? (item.result.images[0] ?? null) : null;
        const detail = item.result?.summary || screenshotTarget(item.call);
        return { kind: "screenshot", title: item.call.title, detail, tone, durationMs, image };
      }
      return { kind: "tool", title: callTitle(item.call), detail: item.result?.summary || item.call.detail, tone, durationMs };
    }
    case "permission": {
      const waiting = item.decision === null && ctx.pendingPermissionId === item.request.id;
      return {
        kind: "permission",
        title: item.request.title,
        detail: waiting ? "Waiting for you" : decisionLabel(item.decision),
        tone: waiting ? "waiting" : "neutral",
      };
    }
    case "question": {
      const waiting = item.state === "pending" && ctx.active;
      const detail = waiting
        ? "Waiting for you"
        : item.state === "answered" && item.answers
          ? item.answers.map(answerText).join(" · ")
          : item.state === "skipped"
            ? "Skipped"
            : "Not answered";
      return { kind: "question", title: firstQuestion(item.request), detail, tone: waiting ? "waiting" : "neutral" };
    }
    case "checkpoint":
      return { kind: "checkpoint", title: `Checkpoint ${item.turn}`, detail: item.sha.slice(0, 7) };
    case "compacted":
      return { kind: "compaction", title: compactionLabel(item), detail: item.summary ? firstLine(item.summary) : null };
    case "turnEnd":
      return { kind: "end", title: `Turn ${item.turn} done`, tone: "done", durationMs: item.ms };
    case "outcome":
      if (item.outcome.kind === "done") return { kind: "end", title: "Done", detail: firstLine(item.outcome.summary) || null, tone: "done" };
      if (item.outcome.kind === "failed") return { kind: "end", title: "Failed", detail: firstLine(item.outcome.error), tone: "failed" };
      return { kind: "end", title: "Stopped" };
    case "widget": {
      // A pinned widget lives in the pinned bar, with no place in the transcript to mark.
      if (item.widget.pinned) return null;
      const waiting = item.widget.waiting && item.submitted === null && ctx.active;
      const detail = waiting ? "Waiting for you" : item.submitted ? "Sent" : null;
      return { kind: "widget", title: item.widget.title || "Widget", detail, tone: waiting ? "waiting" : "neutral" };
    }
    case "scheduleProposal": {
      const waiting = item.state === "pending" && ctx.active;
      const detail = waiting ? "Waiting for you" : item.state === "confirmed" ? "Scheduled" : "Cancelled";
      return { kind: "question", title: `Schedule: ${item.proposal.title}`, detail, tone: waiting ? "waiting" : "neutral" };
    }
    case "problem":
      return { kind: "problem", title: problemLine(item.report) };
    case "mcpServerProposal": {
      const waiting = item.state === "pending" && ctx.active;
      const detail = waiting ? "Waiting for you" : item.state === "added" ? "Added" : "Cancelled";
      return { kind: "question", title: `Add MCP server: ${item.proposal.name}`, detail, tone: waiting ? "waiting" : "neutral" };
    }
    case "text":
    case "thinking":
    case "notice":
    case "hook":
    case "mention":
    case "external":
    case "focus":
    case "discarded":
    case "scheduleFired":
    case "reminder":
    case "memory":
    case "terminalShared":
    case "layout":
    case "turnPaused":
    case "turnTakenOver":
    case "waitingForBudget":
    case "scheduleRunMissed":
      return null;
  }
}

function childTone(status: AgentStatus): MarkerTone {
  if (isActive(status)) return status === "waiting" ? "waiting" : "running";
  if (status === "failed") return "failed";
  return status === "done" ? "done" : "neutral";
}

function decisionLabel(decision: PermissionDecision | null): string {
  switch (decision) {
    case "allowOnce":
      return "Allowed";
    case "allowAlways":
      return "Always allowed";
    case "deny":
      return "Denied";
    case null:
      return "Not answered";
  }
}

function firstLine(text: string): string {
  return text.trim().split("\n")[0];
}
