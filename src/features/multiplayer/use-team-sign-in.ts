// Company sign-in's state for the components (docs/multiplayer/sso.md): the teams' servers with
// this Mac's standing on each, and signing in, opening, asking and signing out.
import { useEffect, useMemo, useState } from "react";
import { create } from "zustand";
import { usePreferences } from "@/features/preferences/store";
import { loadRunners, useRunners } from "@/features/runners/store";
import { useTabs } from "@/features/workspace/tabs-store";
import { api } from "@/lib/api";
import type { ProjectId, TeamInfo } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";
import { errorLine } from "./join-dialog";
import { signInServers, type SignInServer } from "./team-sign-in";

/** The organizations' team profiles, as installed extensions add them. */
const useTeams = create<{ teams: TeamInfo[] }>(() => ({ teams: [] }));

/** The servers of teams with sign-in, with where this Mac stands on each. */
export function useSignInServers(): SignInServer[] {
  const teams = useTeams((s) => s.teams);
  const runners = useRunners((s) => s.list);
  useEffect(() => {
    api.listTeams().then(
      (teams) => useTeams.setState({ teams }),
      () => {},
    );
  }, []);
  return useMemo(() => signInServers(teams, runners), [teams, runners]);
}

/** After joining or leaving: the runners, the projects and the settings it turned on. */
async function refresh(): Promise<void> {
  await Promise.all([loadRunners(), useWorkspace.getState().load(), usePreferences.getState().reload()]);
}

/** One server's sign-in: whether the browser is open for it, and what went wrong. */
export function useSignIn(s: SignInServer) {
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const signIn = async () => {
    setPending(true);
    setError(null);
    try {
      await api.signInToTeam(s.server, s.sso);
      await refresh();
    } catch (err) {
      setError(errorLine(err));
    } finally {
      setPending(false);
    }
  };
  return { pending, error, signIn };
}

/** What happens to one project of a team's server: opening it, or asking and waiting with the code. */
export type ProjectStep = { kind: "idle" } | { kind: "busy" } | { kind: "asked"; code: string } | { kind: "failed"; message: string };

/** Open a project a rule covers, or ask an admin for one, on `s`'s server. */
export function useTeamProject(s: SignInServer, project: ProjectId, onChanged: () => void) {
  const [step, setStep] = useState<ProjectStep>({ kind: "idle" });
  const run = async (work: () => Promise<void>) => {
    try {
      await work();
      await refresh();
      useTabs.getState().openProject(project);
      onChanged();
      setStep({ kind: "idle" });
    } catch (err) {
      setStep({ kind: "failed", message: errorLine(err) });
    }
  };
  const open = () => {
    setStep({ kind: "busy" });
    void run(async () => {
      await api.openTeamProject(s.server, project);
    });
  };
  const ask = () => {
    setStep({ kind: "busy" });
    void run(async () => {
      const status = await api.requestJoin(s.server, project, s.runner?.you?.label ?? "");
      setStep({ kind: "asked", code: status.code });
      await api.awaitAdmission(status.runner);
    });
  };
  return { step, open, ask };
}

/** Sign this Mac out of `s`'s server; the server forgets it too. */
export async function signOut(s: SignInServer): Promise<void> {
  if (!s.runner) return;
  await api.signOutOfTeam(s.runner.id);
  await refresh();
}
