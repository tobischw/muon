// What the composer offers after `@`, and what it asks before sharing a thread.
import type { ExternalAgentSummary } from "@/lib/protocol";
import { mentionTooltip } from "./card";
import { listNames, matchAgents, THREAD_AGENT } from "./mentions";
import type { MentionConfig } from "./use-composer-mentions";

/** One row of the mention menu. `insert` is the name put after the `@`. */
export interface MentionOption {
  id: string;
  name: string;
  insert: string;
  icon: string | null;
  detail: string;
  /** What it is and its skills, from its Agent Card; shown on hover. */
  tooltip: string;
}

/** Matching external agents, then `@agent` (the thread's own agent) when it matches too. */
export function mentionOptions(agents: readonly ExternalAgentSummary[], query: string): MentionOption[] {
  if (agents.length === 0) return [];
  const options: MentionOption[] = matchAgents(agents, query).map((a) => ({
    id: a.id,
    name: a.name,
    insert: a.name,
    icon: a.icon,
    detail: a.source,
    tooltip: mentionTooltip(a),
  }));
  if (THREAD_AGENT.startsWith(query.toLowerCase())) {
    options.push({ id: THREAD_AGENT, name: "Agent", insert: THREAD_AGENT, icon: "lucide:bot", detail: "This thread's agent", tooltip: "" });
  }
  return options;
}

/** "This sends the conversation to River (river.shopify.io)." */
export function consentText(agents: readonly ExternalAgentSummary[]): string {
  return `This sends the conversation to ${listNames(agents.map((a) => `${a.name} (${a.source})`))}.`;
}

const NO_ONE: readonly string[] = [];

/**
 * Mentions for a composer that starts a thread (a new thread or a new project): any of `agents`
 * can be mentioned, and since the thread doesn't exist yet, each first mention asks for consent.
 */
export function newThreadMentions(agents: readonly ExternalAgentSummary[]): MentionConfig {
  return { agents, joined: NO_ONE };
}
