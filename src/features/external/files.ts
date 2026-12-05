// Files and external agents (docs/external-agents.md §8): the words on the reply row, the file
// request card and the policy controls. Pure, so components stay thin.
import type { ExternalFilePolicy, FileAccess, FileShareDecision, FileShareRequest, SharedFile } from "@/lib/protocol";

const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;

/** "Sent 3 files to River"; null when nothing was sent. */
export function sentLine(name: string, sent: readonly SharedFile[]): string | null {
  return sent.length > 0 ? `Sent ${plural(sent.length, "file")} to ${name}` : null;
}

/** The card's heading. */
export function requestTitle(name: string, request: FileShareRequest): string {
  const files = plural(request.files.length, "file");
  return request.by === "agent" ? `${name} asks for ${files}` : `Send ${files} to ${name}?`;
}

/** The files not marked as secrets, and those that are. */
export function splitSecrets(request: FileShareRequest) {
  return {
    ordinary: request.files.filter((f) => !f.secret),
    secrets: request.files.filter((f) => f.secret),
  };
}

/** One line for an answered request. */
export function decisionLine(request: FileShareRequest, decision: FileShareDecision | null, rule: string | null): string {
  const files = plural(request.files.length, "file");
  switch (decision) {
    case null:
      return `Not answered · ${files}`;
    case "allowOnce":
      return `Allowed once · ${files}`;
    case "allowAlways":
      return `Always allowed ${rule ?? ""}`.trim();
    case "allowWithSecrets":
      return `Allowed, secrets included · ${files}`;
    case "deny":
      return `Declined · ${files}`;
  }
}

export const ACCESS_LABEL: Record<FileAccess, string> = {
  ask: "Ask each time",
  allowReads: "Send matching files",
  never: "Never send files",
};

/** The access choices worth offering: "Send matching files" only when the agent declares globs to match. */
export function accessChoices(policy: ExternalFilePolicy): FileAccess[] {
  return policy.declaredGlobs.length > 0 ? ["ask", "allowReads", "never"] : ["ask", "never"];
}

/** How the agent gets files, in a few words. */
export function policySummary(policy: ExternalFilePolicy): string {
  if (policy.access === "never") return "Never gets files";
  if (policy.globs.length === 0) return "Asks before sending files";
  return `Sends ${policy.globs.join(", ")} without asking`;
}

/** Arguments for `setExternalFileAccess` that change only the access. */
export function withAccess(policy: ExternalFilePolicy, access: FileAccess): [FileAccess | null, string[]] {
  // Choosing what the agent declares again follows its declaration.
  const chosen = access === policy.declaredAccess ? null : access;
  return [chosen, policy.userGlobs];
}

/** Arguments for `setExternalFileAccess` that drop one "Always allow" glob. */
export function withoutGlob(policy: ExternalFilePolicy, glob: string): [FileAccess | null, string[]] {
  return [policy.userAccess, policy.userGlobs.filter((g) => g !== glob)];
}
