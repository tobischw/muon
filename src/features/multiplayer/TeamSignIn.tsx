import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { PanelMessage } from "@/features/inspector/PanelMessage";
import { useTabs } from "@/features/workspace/tabs-store";
import { api } from "@/lib/api";
import type { TeamDirectory } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { errorLine } from "./join-dialog";
import { needingSignIn, signedInAs, signInAction, standingLine, teamProjects, type SignInServer, type TeamProject } from "./team-sign-in";
import { signOut, useSignIn, useSignInServers, useTeamProject } from "./use-team-sign-in";

/** The start page's and the Join sheet's rows: each team server this Mac isn't signed in to (ux §4a). */
export function SignInRows({ className }: { className?: string }) {
  const servers = needingSignIn(useSignInServers());
  if (servers.length === 0) return null;
  return (
    <section className={cn("flex flex-col", className)}>
      {servers.map((s) => (
        <SignInRow key={s.server.url} s={s} />
      ))}
    </section>
  );
}

function SignInRow({ s }: { s: SignInServer }) {
  const { pending, error, signIn } = useSignIn(s);
  const line = error ?? (pending ? "Finish signing in in your browser." : standingLine(s));
  return (
    <div className="flex items-center gap-3 px-3 py-2">
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="truncate font-medium">{s.server.name}</span>
        {line && <span className={cn("text-sm", error ? "text-status-failed" : "text-muted-foreground")}>{line}</span>}
      </span>
      <Button size="sm" disabled={pending} onClick={() => void signIn()}>
        {signInAction(s)}
      </Button>
    </div>
  );
}

/** The Team view in the sidebar: each team server's projects once signed in, else its sign-in row. */
export function TeamView() {
  const servers = useSignInServers();
  if (servers.length === 0) return <PanelMessage>No team on this Mac signs in with a company account.</PanelMessage>;
  return (
    <div className="flex h-full min-h-0 flex-col overflow-y-auto px-2 py-2">
      {servers.map((s) => (s.standing === "signedIn" ? <ServerProjects key={s.server.url} s={s} /> : <SignInRow key={s.server.url} s={s} />))}
    </div>
  );
}

/** One server's projects: yours, then those a rule opens at once, then those to ask for. */
function ServerProjects({ s }: { s: SignInServer }) {
  const [directory, setDirectory] = useState<TeamDirectory | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [fetched, setFetched] = useState(0);
  useEffect(() => {
    let current = true;
    api.teamDirectory(s.server).then(
      (found) => current && (setDirectory(found), setProblem(null)),
      (err) => current && setProblem(errorLine(err)),
    );
    return () => {
      current = false;
    };
  }, [s.server, fetched]);
  const projects = teamProjects(s.runner, directory);
  const refetch = () => setFetched((n) => n + 1);
  return (
    <section className="flex flex-col pb-3">
      <h3 className="truncate px-2 pb-1 text-xs font-medium text-muted-foreground uppercase">{s.server.name}</h3>
      {projects.map((p) => (
        <ProjectRow key={p.id} s={s} project={p} onChanged={refetch} />
      ))}
      {problem && <p className="px-2 text-sm text-muted-foreground">{problem}</p>}
    </section>
  );
}

function ProjectRow({ s, project, onChanged }: { s: SignInServer; project: TeamProject; onChanged: () => void }) {
  const { step, open, ask } = useTeamProject(s, project.id, onChanged);
  if (project.kind === "in") {
    return (
      <button type="button" onClick={() => useTabs.getState().openProject(project.id)} className="truncate rounded-md px-2 py-1.5 text-left hover:bg-accent">
        {project.name}
      </button>
    );
  }
  const line = step.kind === "asked" ? `Asked · code ${step.code}` : step.kind === "failed" ? step.message : null;
  return (
    <div className="group flex items-center gap-2 rounded-md px-2 py-1.5 hover:bg-accent" title={project.description}>
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="truncate text-muted-foreground">{project.name}</span>
        {line && <span className="text-xs text-muted-foreground">{line}</span>}
      </span>
      {step.kind !== "asked" && (
        <Button
          size="xs"
          variant="ghost"
          disabled={step.kind === "busy"}
          onClick={project.kind === "open" ? open : ask}
          className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
        >
          {project.kind === "open" ? "Open" : "Ask to join"}
        </Button>
      )}
    </div>
  );
}

/** Settings → Multiplayer: the team servers this Mac is signed in to, each with Sign out. */
export function SignedInRows() {
  const servers = useSignInServers().filter((s) => s.standing === "signedIn");
  if (servers.length === 0) return null;
  return (
    <div className="flex flex-col py-2 pl-5">
      {servers.map((s) => (
        <SignedInRow key={s.server.url} s={s} />
      ))}
    </div>
  );
}

function SignedInRow({ s }: { s: SignInServer }) {
  const [confirming, setConfirming] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const leave = () => signOut(s).catch((err) => setError(errorLine(err)));
  return (
    <div className="flex flex-col gap-1 py-2">
      <div className="flex items-center gap-3">
        <span className="min-w-0 flex-1 truncate">{s.server.name}</span>
        <span className="truncate text-muted-foreground">{signedInAs(s)}</span>
        {!confirming && (
          <Button size="sm" variant="ghost" onClick={() => setConfirming(true)}>
            Sign out
          </Button>
        )}
      </div>
      {confirming && (
        <div className="flex items-center gap-2 text-sm">
          <span className="min-w-0 flex-1 text-muted-foreground">Sign out of {s.server.name}? Its projects leave Muon here. Your threads there stay.</span>
          <Button size="sm" variant="ghost" onClick={() => setConfirming(false)}>
            Cancel
          </Button>
          <Button size="sm" onClick={() => void leave()}>
            Sign out
          </Button>
        </div>
      )}
      {error && <p className="text-sm text-status-failed">{error}</p>}
    </div>
  );
}
