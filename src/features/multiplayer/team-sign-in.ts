// Company sign-in to a team's servers (docs/multiplayer/sso.md, ux §4a): which servers offer it,
// where this Mac stands with each, and what the Team view lists for one. Pure; the components
// only render it.
import type { RunnerSummary, TeamDirectory, TeamInfo, TeamServer, TeamSso } from "@/lib/protocol";
import { sameUrl } from "./join-dialog";

/** Where this Mac stands with a team's server. */
export type Standing = "signedOut" | "signedIn" | "signInAgain" | "removed";

/** A server of a team whose profile names its identity provider. */
export interface SignInServer {
  team: TeamInfo;
  server: TeamServer;
  sso: TeamSso;
  /** This Mac's link to the server, once it signed in (or joined some other way). */
  runner: RunnerSummary | null;
  standing: Standing;
}

/** The servers of teams with sign-in, once each, with this Mac's link to each. */
export function signInServers(teams: readonly TeamInfo[], runners: readonly RunnerSummary[]): SignInServer[] {
  const seen = new Set<string>();
  const out: SignInServer[] = [];
  for (const team of teams) {
    if (!team.sso) continue;
    for (const server of team.servers) {
      const url = sameUrl(server.url);
      if (seen.has(url)) continue;
      seen.add(url);
      const runner = runners.find((r) => r.kind === "shared" && sameUrl(r.url) === url) ?? null;
      out.push({ team, server, sso: team.sso, runner, standing: standingOf(runner) });
    }
  }
  return out;
}

function standingOf(runner: RunnerSummary | null): Standing {
  if (!runner) return "signedOut";
  if (runner.state === "signInAgain") return "signInAgain";
  // A team's server refuses only someone it removed, or a device revoked there.
  if (runner.state === "authFailed") return "removed";
  return "signedIn";
}

/** The servers that need signing in, for the start page and the Join sheet. */
export function needingSignIn(servers: readonly SignInServer[]): SignInServer[] {
  return servers.filter((s) => s.standing !== "signedIn");
}

/** The button for a server that isn't signed in; null once it is. */
export function signInAction(s: SignInServer): string | null {
  switch (s.standing) {
    case "signedOut":
      return `Sign in with ${s.team.name}`;
    case "signInAgain":
    case "removed":
      return "Sign in again";
    case "signedIn":
      return null;
  }
}

/** The one muted line beside a server that isn't signed in, or null. */
export function standingLine(s: SignInServer): string | null {
  return s.standing === "removed" ? `Your ${s.team.name} account no longer has access to ${s.server.name}.` : null;
}

/** Who this Mac is signed in as, for Settings: their name on the server. */
export function signedInAs(s: SignInServer): string | null {
  return s.standing === "signedIn" ? (s.runner?.you?.label ?? null) : null;
}

/** A project of a team's server, as the Team view lists it. */
export interface TeamProject {
  id: string;
  name: string;
  description?: string;
  /** `in`: yours already; `open`: a rule lets you in at once; `ask`: an admin lets you in. */
  kind: "in" | "open" | "ask";
}

/** The Team view's rows for one server: the projects you're in, then those you can open, then those to ask for, each by name. */
export function teamProjects(runner: RunnerSummary | null, directory: TeamDirectory | null): TeamProject[] {
  const byName = (a: TeamProject, b: TeamProject) => a.name.localeCompare(b.name);
  const inside: TeamProject[] = (runner?.projects ?? []).map((p) => ({ id: p.id, name: p.name, kind: "in" }));
  const known = new Set(inside.map((p) => p.id));
  const listed: TeamProject[] = (directory?.projects ?? [])
    .filter((p) => !known.has(p.id))
    .map((p) => ({ id: p.id, name: p.name, description: p.description, kind: p.role ? "open" : "ask" }));
  const of = (kind: TeamProject["kind"]) => listed.filter((p) => p.kind === kind).sort(byName);
  return [...inside.sort(byName), ...of("open"), ...of("ask")];
}
