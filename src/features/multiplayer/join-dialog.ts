// The join sheet's logic (docs/multiplayer/ux.md §4): what was pasted, whether the computer can be
// checked in advance, when Join is possible, the team servers to pick from, and errors in one line.
// Pure; JoinDialog only renders it.
import type { InvitePreview, TeamDirectory, TeamInfo, TeamServer } from "@/lib/protocol";
import type { JoinInput } from "./join-input";

export type JoinStep =
  | { kind: "form" }
  /** In the waiting room: `code` to read out to `to`. */
  | { kind: "waiting"; code: string; to: string }
  | { kind: "refused"; message: string };

/** The servers every team names, once each, in the order the teams list them. */
export function teamServers(teams: readonly TeamInfo[]): TeamServer[] {
  const seen = new Set<string>();
  const servers: TeamServer[] = [];
  for (const server of teams.flatMap((t) => t.servers)) {
    const url = sameUrl(server.url);
    if (seen.has(url)) continue;
    seen.add(url);
    servers.push(server);
  }
  return servers;
}

/** The team server at `address`, if a team names one there: its key is known up front. */
export function serverAt(address: string, servers: readonly TeamServer[]): TeamServer | null {
  const wanted = sameUrl(address);
  return wanted ? (servers.find((s) => sameUrl(s.url) === wanted) ?? null) : null;
}

/**
 * Whether Muon can check the computer before anything is sent: a link carries its key, and a team
 * names its servers' keys. Only a code for an address no team knows is trusted on first use.
 */
export function checkedInAdvance(input: JoinInput, address: string, servers: readonly TeamServer[]): boolean {
  if (input.kind !== "code") return true;
  return serverAt(input.address ?? address, servers) !== null;
}

/** The address a code goes to: the one pasted with it, or the one typed. */
export function codeAddress(input: JoinInput, typed: string): string | null {
  if (input.kind !== "code") return null;
  return (input.address ?? typed).trim() || null;
}

/** Whether Join can be pressed for a pasted invite. */
export function canJoin(input: JoinInput, preview: InvitePreview | null, name: string, typedAddress: string, busy: boolean): boolean {
  if (busy || !name.trim() || !preview || preview.problem) return false;
  if (input.kind === "link") return true;
  return input.kind === "code" && codeAddress(input, typedAddress) !== null;
}

/** What a team server's row says when it lists nothing to pick. */
export function directoryLine(directory: TeamDirectory): string | null {
  if (directory.waiting) return "Waiting to be let in.";
  if (!directory.member) return "Ask to join to see its projects.";
  if (directory.projects.length === 0) return "Nothing else is listed for you.";
  return null;
}

/** Who to read the code to: the inviter, or whoever runs the server. */
export function readCodeTo(preview: InvitePreview | null, server: TeamServer | null): string {
  if (preview?.inviter) return preview.inviter;
  if (server) return `whoever runs ${server.name}`;
  return "the person who invited you";
}

/** An engine error in one line, without "Error:" prefixes or the causes after it. */
export function errorLine(error: unknown): string {
  const text = error instanceof Error ? error.message : String(error);
  const first = text.replace(/^(Error:\s*)+/i, "").split(/\n|: (?=[A-Z])/)[0].trim();
  if (!first) return "Something went wrong.";
  return /[.!?…]$/.test(first) ? first : `${first}.`;
}

/** A server address as compared: without case or a trailing slash. */
export function sameUrl(url: string): string {
  return url.trim().replace(/\/+$/, "").toLowerCase();
}
