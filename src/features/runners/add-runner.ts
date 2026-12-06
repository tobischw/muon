// "Add a runner" (docs/remote-runners.md §15): three ways in, the commands that set a server up,
// and the steps of pasting its owner invite. Pure; AddRunnerDialog only renders it.
import type { InvitePreview, JoinStatus, RunnerProfile, RunnerSummary, TeamInfo } from "@/lib/protocol";
import { inviteProblemLine } from "@/features/multiplayer/invites";

export type AddRunnerChoice = "server" | "team" | "thisMac";

export type AddRunnerStep =
  | { kind: "choose" }
  /** A server I control: the commands to run there, and the link `up` prints. */
  | { kind: "server" }
  /** My team's server: Join a project, which lists the teams' servers and takes their links. */
  | { kind: "join" }
  /** This Mac: share a project instead. */
  | { kind: "thisMac" }
  /** A runner that only pairs over HTTP with a token (`muon-runner pair-token`). */
  | { kind: "older" }
  /** The invite is redeemed: `code` shows on both sides until the runner lets this Mac in. */
  | { kind: "waiting"; code: string; runner: string; to: string }
  | { kind: "added"; runner: RunnerSummary }
  | { kind: "refused"; message: string };

export type AddRunnerAction =
  | { type: "choose"; choice: AddRunnerChoice }
  | { type: "older" }
  | { type: "back" }
  | { type: "redeemed"; status: JoinStatus; to: string }
  | { type: "added"; runner: RunnerSummary }
  | { type: "failed"; message: string };

export const START: AddRunnerStep = { kind: "choose" };

export function reduceAddRunner(step: AddRunnerStep, action: AddRunnerAction): AddRunnerStep {
  switch (action.type) {
    case "choose":
      return { kind: action.choice === "team" ? "join" : action.choice };
    case "older":
      return { kind: "older" };
    case "back":
      // Back from a server's paste or the older form goes to the choices; nothing in flight is undone.
      return step.kind === "older" ? { kind: "server" } : START;
    case "redeemed":
      return { kind: "waiting", code: action.status.code, runner: action.status.runner, to: action.to };
    case "added":
      return { kind: "added", runner: action.runner };
    case "failed":
      return step.kind === "waiting" ? { kind: "refused", message: action.message } : step;
  }
}

export interface ChoiceLine {
  choice: AddRunnerChoice;
  title: string;
  line: string;
}

/** The three ways to add a computer, with a line on each. A team's name shows once one is installed. */
export function choiceLines(teams: readonly TeamInfo[]): ChoiceLine[] {
  const named = teams.filter((t) => t.servers.length > 0).map((t) => t.name);
  return [
    { choice: "server", title: "A server I control", line: "Install muon-runner there, then paste the link it prints." },
    {
      choice: "team",
      title: "My team's server",
      line: named.length > 0 ? `Pick one of ${named.join(" or ")}'s servers, or paste a link.` : "Paste the link your team gave you.",
    },
    { choice: "thisMac", title: "This Mac", line: "Share a project from here instead. Others work on it while Muon is open." },
  ];
}

/** Where the install script is published with every release (scripts/install-runner.sh). */
export const INSTALL_SCRIPT_URL = "https://github.com/tobischw/muon/releases/latest/download/install-runner.sh";

/** The lines to run on the server: download and run the install script, then `up` with the profile. */
export function setupCommands(profile: RunnerProfile | null): string[] {
  const up = profile ? `muon-runner up --profile ${profile.id}` : "muon-runner up";
  return [`curl -fsSL ${INSTALL_SCRIPT_URL} -o install-runner.sh && sh install-runner.sh`, up];
}

/** The profile picked by default: the first one, as `up` would offer it first. */
export function defaultProfile(profiles: readonly RunnerProfile[]): RunnerProfile | null {
  return profiles[0] ?? null;
}

/**
 * Why a pasted link can't add a runner of yours, or null when it can: `up` and `pair` print owner
 * invites. An invite to someone's project belongs in Join a project.
 */
export function ownerInviteProblem(preview: InvitePreview | null): string | null {
  if (!preview) return null;
  if (preview.problem) return inviteProblemLine(preview.problem, preview.inviter);
  if (preview.byCode) return "Paste the whole link muon-runner printed, not a code.";
  if (preview.role !== "owner") return "That's an invite to someone's project. Open Join a project for it.";
  return null;
}

/** Whether Add can be pressed: a checked owner invite and a name for this Mac. */
export function canAdd(preview: InvitePreview | null, name: string, busy: boolean): boolean {
  return !busy && !!preview && ownerInviteProblem(preview) === null && name.trim().length > 0;
}
