// Turning external agents off and on (`externalAgents.disabled`), and where each one comes from,
// for Settings → External agents, the extension page and the composer.
import type { ExternalAgentSummary, JsonValue } from "@/lib/protocol";
import { asStringList } from "@/features/preferences/model";

/** The setting listing the ids of agents that can't be mentioned. */
export const DISABLED_AGENTS_KEY = "externalAgents.disabled";

/** The disabled list with `id` turned on or off; unchanged ids keep their order. */
export function withAgentEnabled(disabled: readonly string[], id: string, enabled: boolean): string[] {
  const rest = disabled.filter((d) => d !== id);
  return enabled ? rest : [...rest, id];
}

/**
 * The agents with `enabled` taken from the setting's current value, so a toggle shows at once.
 * `undefined` (settings not loaded yet) keeps what the engine reported.
 */
export function withEnabled(agents: ExternalAgentSummary[], setting: JsonValue | undefined): ExternalAgentSummary[] {
  if (setting === undefined) return agents;
  const disabled = asStringList(setting);
  if (agents.every((a) => a.enabled === !disabled.includes(a.id))) return agents;
  return agents.map((a) => ({ ...a, enabled: !disabled.includes(a.id) }));
}

/** The agents the composer offers after `@`: turned-off ones stay plain text. */
export function mentionable(agents: readonly ExternalAgentSummary[]): ExternalAgentSummary[] {
  return agents.filter((a) => a.enabled);
}

/** Where an agent is declared: an extension (by name, when it's known) or a `~/.muon/agents` file. */
export type AgentOrigin = { kind: "extension"; extensionId: string; name: string } | { kind: "file"; path: string | null };

export function agentOrigin(agent: ExternalAgentSummary, extensions: readonly { id: string; displayName: string }[]): AgentOrigin {
  if (agent.extensionId) {
    const id = agent.extensionId;
    return { kind: "extension", extensionId: id, name: extensions.find((e) => e.id === id)?.displayName ?? id };
  }
  return { kind: "file", path: agent.file };
}

/** The participant id of an agent an extension declares as `id`. */
export function contributedAgentId(extensionId: string, id: string): string {
  return `${extensionId}/${id}`;
}
