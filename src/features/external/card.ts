// What an external agent's Agent Card says, in a few plain lines (docs/external-agents.md §10).
import type { AgentCardInfo, CardSignature, ExternalAgentSummary } from "@/lib/protocol";

/** "v2.1.0 · Shopify · A2A 1.0 over JSON-RPC, streams". */
export function cardSummary(card: AgentCardInfo): string {
  const parts: string[] = [];
  if (card.version) parts.push(`v${card.version.replace(/^v/i, "")}`);
  if (card.provider) parts.push(card.provider.organization);
  if (card.endpoint) {
    const binding = card.endpoint.binding.toUpperCase() === "JSONRPC" ? "JSON-RPC" : card.endpoint.binding;
    parts.push(`A2A ${card.endpoint.protocolVersion} over ${binding}${card.streaming ? ", streams" : ""}`);
  }
  return parts.join(" · ");
}

/** The signature status in a few words; never alarming unless it doesn't match. */
export function signatureLabel(signature: CardSignature): string {
  const detail = signature.detail ? `: ${signature.detail}` : "";
  switch (signature.state) {
    case "verified":
      return signature.detail ?? "Signed";
    case "invalid":
      return signature.detail ?? "The signature doesn't match the card";
    case "unverified":
      return `Signed, not verified${detail}`;
    case "unsigned":
      return "Unsigned card";
  }
}

/** What the credential field asks for, and whether Muon can send what the card wants. */
export function authLine(card: AgentCardInfo): string | null {
  if (!card.auth.needs) return null;
  return card.auth.supported ? `Needs ${card.auth.needs}` : `Needs ${card.auth.needs}, which Muon can't send yet`;
}

/** Media types match like the engine's: wildcards, parameters ignored, bare families on older cards. */
export function acceptsMediaType(modes: readonly string[], mediaType: string): boolean {
  if (modes.length === 0) return true;
  const essence = (m: string) => m.split(";")[0].trim().toLowerCase();
  const type = essence(mediaType);
  const family = type.split("/")[0];
  return modes.some((raw) => {
    const mode = essence(raw);
    if (mode === "*/*" || mode === "*" || mode === "file") return true;
    if (["text", "image", "audio", "video"].includes(mode)) return family === mode;
    if (mode === "data") return type === "application/json";
    if (mode.endsWith("/*")) return family === mode.slice(0, -2);
    return mode === type;
  });
}

/** The tooltip of an agent in the @ menu: what it is, then each skill with an example. */
export function mentionTooltip(agent: Pick<ExternalAgentSummary, "description" | "card">): string {
  const lines = agent.description ? [agent.description] : [];
  for (const skill of agent.card?.skills ?? []) {
    const example = skill.examples[0] ? ` (e.g. "${skill.examples[0]}")` : "";
    lines.push(`• ${skill.name}${skill.description ? `: ${skill.description}` : ""}${example}`);
  }
  return lines.join("\n");
}

/** A problem as one line: "skills[0].tags is required by A2A". */
export function problemLine(problem: AgentCardInfo["problems"][number]): string {
  return problem.path ? `${problem.path} ${problem.message}` : `The card ${problem.message}`;
}

/** "Read 5 min ago", or why it's an older copy. */
export function freshness(card: AgentCardInfo, now: number = Date.now()): string {
  const minutes = Math.max(0, Math.round((now - card.fetchedAt) / 60_000));
  const ago = minutes < 1 ? "just now" : minutes < 60 ? `${minutes} min ago` : minutes < 48 * 60 ? `${Math.round(minutes / 60)} h ago` : `${Math.round(minutes / 1440)} days ago`;
  return card.stale ? `Couldn't read it now; showing the copy from ${ago}` : `Read ${ago}`;
}

/**
 * Before sending: attachments a mentioned agent's card says it doesn't take, as one line ("River
 * doesn't take shot.png (image/png), so it won't get it."). Files whose type the browser can't
 * tell are left to the engine, which checks their contents.
 */
export function unacceptedNote(
  agents: readonly Pick<ExternalAgentSummary, "name" | "card">[],
  files: readonly { name: string; type: string }[],
): string | null {
  const lines: string[] = [];
  for (const agent of agents) {
    const modes = agent.card?.inputModes ?? [];
    const refused = files.filter((f) => f.type && !acceptsMediaType(modes, f.type));
    if (refused.length === 0) continue;
    const list = refused.map((f) => `${f.name} (${f.type})`).join(", ");
    lines.push(`${agent.name} doesn't take ${list}, so it won't get ${refused.length === 1 ? "it" : "them"}.`);
  }
  return lines.length > 0 ? lines.join(" ") : null;
}
