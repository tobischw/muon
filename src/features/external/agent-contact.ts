// Whether the thread's agent may ask an external agent on its own (docs/external-agents.md §9):
// the words on its card and the policy controls. Pure, so components stay thin.
import type { AgentContact, AgentContactPolicy, ExternalAskRequest, PermissionDecision } from "@/lib/protocol";

export const CONTACT_CHOICES: readonly AgentContact[] = ["ask", "allow", "never"];

/** As a choice in "Agent can ask it: …". */
export const CONTACT_LABEL: Record<AgentContact, string> = {
  ask: "Ask me each time",
  allow: "Allowed",
  never: "Never",
};

/** One line for the "Shared with" menu and Settings. */
export function contactSummary(policy: AgentContactPolicy): string {
  const declared = policy.user === null && policy.declared !== "ask" ? " (as it declares)" : "";
  switch (policy.contact) {
    case "ask":
      return "The agent asks you before contacting it";
    case "allow":
      return `The agent may contact it without asking${declared}`;
    case "never":
      return `The agent can't contact it${declared}`;
  }
}

/** What the user's choice becomes: picking what it declares goes back to following it. */
export function contactChoice(policy: AgentContactPolicy, contact: AgentContact): AgentContact | null {
  return contact === policy.declared ? null : contact;
}

/** The card's lines under the message: what goes along, and the consent it gives. */
export function askCardLines(ask: ExternalAskRequest): string[] {
  const lines = [ask.sharesThread ? "Shares the thread and this message" : "Shares just this message"];
  if (ask.files.length > 0) lines.push(`Files, per your file rules: ${ask.files.join(", ")}`);
  if (ask.joins) lines.push(`Allowing also shares this thread with ${ask.name} (${ask.source}), as mentioning it would.`);
  return lines;
}

/** One line for an answered card. */
export function askDecisionLine(ask: ExternalAskRequest, decision: PermissionDecision | null): string {
  switch (decision) {
    case null:
      return `Not answered · ask ${ask.name}`;
    case "allowOnce":
      return `Allowed · asked ${ask.name}`;
    case "allowAlways":
      return `Always allowed · ${ask.name} in this project`;
    case "deny":
      return `Declined · ask ${ask.name}`;
  }
}
