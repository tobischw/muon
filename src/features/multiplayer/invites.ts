// What the share dialog offers and the join sheet says (docs/multiplayer/ux.md §3, §4, §14). Pure.
import type { InvitePreview, InviteProblem, Role, TurnMode } from "@/lib/protocol";
import { ROLE_LABEL } from "./people";

const HOUR = 3_600_000;

export const EXPIRY_OPTIONS: readonly { label: string; ms: number }[] = [
  { label: "1 hour", ms: HOUR },
  { label: "1 day", ms: 24 * HOUR },
  { label: "7 days", ms: 7 * 24 * HOUR },
  { label: "30 days", ms: 30 * 24 * HOUR },
];

export const DEFAULT_EXPIRY = EXPIRY_OPTIONS[1].ms;

export const TURN_MODE_LABEL: Record<TurnMode, string> = {
  members: "Each person's own account",
  host: "This Mac's keys",
};

/** The first-share note under the dialog's fields: what sharing means, in plain words. */
export function firstShareNote(projectName: string, turns: TurnMode): string[] {
  return [
    `Everyone you invite sees every thread in ${projectName}, including what agents ran and printed.`,
    "They can't see your other projects, your keys or your settings.",
    turns === "host" ? "Your keys pay for their turns." : "Their turns use their own keys.",
    "Commands they ask for run on this Mac and wait for an approver.",
  ];
}

/** "Tobi invited you as a Collaborator." */
export function invitedLine(preview: InvitePreview): string | null {
  if (!preview.inviter || !preview.role) return null;
  const role = ROLE_LABEL[preview.role];
  return `${preview.inviter} invited you as ${/^[AEIOU]/.test(role) ? "an" : "a"} ${role}.`;
}

/** The join sheet's "You can …" lines for a role, on a computer called `host`. */
export function youCanLines(role: Role, host: string): string[] {
  const sees = "see threads, diffs and files";
  switch (role) {
    case "viewer":
      return [`${sees}.`];
    case "commenter":
      return [`${sees}, and comment.`];
    default: {
      const more = role === "collaborator" ? "message agents" : role === "approver" ? "message agents and allow commands" : "message agents, allow commands and invite people";
      return [`${sees}, and ${more}.`, `Your turns use your own keys. Commands run on ${host}, not on your computer.`];
    }
  }
}

/** One line for an invite that can't be used, and nothing else to do (ux §4, §14). */
export function inviteProblemLine(problem: InviteProblem, inviter: string | undefined): string {
  const ask = inviter ? ` Ask ${inviter} for a new one.` : "";
  return problem === "expired" ? `This invite has expired.${ask}` : "This invite isn't valid.";
}

/** "today at 14:02", "tomorrow at 14:02", or a date. */
export function whenLabel(at: number, now: number): string {
  const date = new Date(at);
  const time = date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  const days = Math.round((startOfDay(at) - startOfDay(now)) / (24 * HOUR));
  if (days === 0) return `today at ${time}`;
  if (days === 1) return `tomorrow at ${time}`;
  return `${date.toLocaleDateString([], { month: "short", day: "numeric" })} at ${time}`;
}

function startOfDay(at: number): number {
  const date = new Date(at);
  date.setHours(0, 0, 0, 0);
  return date.getTime();
}

/** Whether pasted text looks like an invite link, so the sheet can show its terms. */
export function isInviteLink(text: string): boolean {
  return text.trim().startsWith("muon://join#");
}
