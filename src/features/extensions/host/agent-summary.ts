// What frames see of agents (docs/extensions-design.md §8): a small summary with cost, a plain
// transcript, and lite events. Pure, so the shapes are tested; `frames.ts` feeds them the stores.
import type { AgentEventLite, AgentSummary, TranscriptItem as FrameTranscriptItem, WaitingFor } from "@/lib/extension-host-api";
import type { AgentEvent, ModelInfo, ModelPricing, PermissionRequest, QuestionRequest, Usage } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";

/** USD for `usage` at `pricing` (per million tokens); unknown prices count as free. */
export function costUsd(usage: Usage, pricing: ModelPricing | null | undefined): number {
  if (!pricing) return 0;
  const perToken = (price: number | null) => (price ?? 0) / 1_000_000;
  return (
    usage.inputTokens * perToken(pricing.input) +
    usage.outputTokens * perToken(pricing.output) +
    usage.cacheReadTokens * perToken(pricing.cacheRead) +
    usage.cacheWriteTokens * perToken(pricing.cacheWrite)
  );
}

/** The pricing of `model`, given qualified (`provider:model`) or bare. */
export function pricingOf(models: readonly ModelInfo[], model: string): ModelPricing | null {
  const found = models.find((m) => m.id === model) ?? models.find((m) => m.id.endsWith(`:${model}`));
  return found?.pricing ?? null;
}

/** A permission prompt as frames see it: what it asks only with `transcripts`. */
function permissionWait(request: PermissionRequest, transcripts: boolean): WaitingFor {
  const wait: WaitingFor = { requestId: request.id, kind: "permission", title: "Needs your permission" };
  return transcripts ? { ...wait, permission: { tool: request.tool, title: request.title, detail: request.detail } } : wait;
}

/** Questions as frames see them: their text only with `transcripts`. */
function questionWait(request: QuestionRequest, transcripts: boolean): WaitingFor {
  const wait: WaitingFor = { requestId: request.id, kind: "question", title: "Has a question" };
  return transcripts ? { ...wait, questions: request.questions } : wait;
}

/** What the agent waits on the user for now: a permission prompt first, then questions. */
export function waitingFor(agent: AgentState, transcripts: boolean): WaitingFor | null {
  if (agent.pendingPermission) return permissionWait(agent.pendingPermission, transcripts);
  if (agent.pendingQuestion) return questionWait(agent.pendingQuestion, transcripts);
  return null;
}

/** With `transcripts`, `waiting` says what the agent asks; without, only that it asks. */
export function toAgentSummary(agent: AgentState, models: readonly ModelInfo[], transcripts: boolean): AgentSummary {
  const { info } = agent;
  return {
    id: info.id,
    parentId: info.parentId,
    projectId: info.projectId,
    title: info.title,
    kind: info.kind,
    status: agent.status,
    activity: agent.activity,
    model: info.options.model,
    costUsd: costUsd(agent.usage, pricingOf(models, info.options.model)),
    startedAt: agent.startedAt,
    branch: info.branch,
    color: info.color,
    archived: agent.archived,
    waiting: waitingFor(agent, transcripts),
  };
}

/** Messages and tool calls, without thinking, widgets or internal notices. */
export function toTranscript(agent: AgentState): FrameTranscriptItem[] {
  return agent.transcript.flatMap((item): FrameTranscriptItem[] => {
    switch (item.kind) {
      case "user":
        return [{ kind: "user", at: item.at, text: item.text }];
      case "text":
        return [{ kind: "assistant", at: item.at, text: item.text }];
      case "tool":
        return [{ kind: "tool", at: item.at, name: item.call.name, title: item.call.title, ok: item.result ? item.result.ok : null }];
      default:
        return [];
    }
  });
}

/**
 * The lite event for an engine event, given the agent's state after it. Text and tool events, and
 * what a waiting agent asks, are only produced with `transcripts`; events frames don't see give null.
 */
export function toEventLite(event: AgentEvent, agent: AgentState, models: readonly ModelInfo[], transcripts: boolean): AgentEventLite | null {
  const summary = () => toAgentSummary(agent, models, transcripts);
  const agentId = agent.info.id;
  switch (event.type) {
    case "spawned":
      return { type: "spawned", agent: summary() };
    case "status":
    case "usage":
    case "configured":
    case "retitled":
    case "archived":
    case "permissionResolved":
    case "questionAnswered":
      return { type: "status", agent: summary() };
    case "permissionRequested":
      return { type: "waiting", agentId, ...permissionWait(event.request, transcripts) };
    case "questionAsked":
      return { type: "waiting", agentId, ...questionWait(event.request, transcripts) };
    case "finished":
      return { type: "finished", agent: summary() };
    case "tasksChanged":
      return { type: "tasks", agentId };
    case "textDelta":
      return transcripts ? { type: "text", agentId, text: event.text } : null;
    case "toolStarted":
      return transcripts ? { type: "tool", agentId, name: event.call.name, title: event.call.title } : null;
    case "toolFinished": {
      if (!transcripts) return null;
      const call = agent.transcript.find((item) => item.kind === "tool" && item.call.id === event.result.callId);
      if (call?.kind !== "tool") return null;
      return { type: "tool", agentId, name: call.call.name, title: call.call.title, ok: event.result.ok };
    }
    default:
      return null;
  }
}
