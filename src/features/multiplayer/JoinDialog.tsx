import { useEffect, useMemo, useState } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { usePreferences } from "@/features/preferences/store";
import { useTabs } from "@/features/workspace/tabs-store";
import { api } from "@/lib/api";
import type { InvitePreview, JoinStatus, ProjectId, TeamDirectory, TeamServer } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";
import { LOCKED_OFF_LINE, lockedOff } from "./access";
import { inviteProblemLine, invitedLine, whenLabel, youCanLines } from "./invites";
import { canJoin, checkedInAdvance, codeAddress, directoryLine, errorLine, readCodeTo, serverAt, teamServers, type JoinStep } from "./join-dialog";
import { readJoinInput } from "./join-input";
import { SignInRows } from "./TeamSignIn";

/** What opens once let in: the invite's project, the one picked from a list, or a server's list. */
type Opens = { kind: "invite" } | { kind: "project"; project: ProjectId } | { kind: "server" };

/**
 * Join a project (ux §4): paste a link, or a code with its address, or pick a project a team's
 * server lists. Then wait, with the code to read out, until someone lets you in.
 */
export function JoinDialog({ invite: opened, onClose }: { invite?: string; onClose: () => void }) {
  const [text, setText] = useState(opened ?? "");
  const [typedAddress, setTypedAddress] = useState("");
  // Your name from Settings → Multiplayer, to start from.
  const savedName = usePreferences((s) => s.prefs?.values["multiplayer.name"]);
  const [name, setName] = useState(typeof savedName === "string" ? savedName.trim() : "");
  const [preview, setPreview] = useState<InvitePreview | null>(null);
  const [servers, setServers] = useState<TeamServer[]>([]);
  // Bumped when this device was let in to a server: its list is fetched again.
  const [letIn, setLetIn] = useState(0);
  const [step, setStep] = useState<JoinStep>({ kind: "form" });
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const input = useMemo(() => readJoinInput(text), [text]);
  // A link can still open this sheet when the organization keeps shared projects off.
  const locked = usePreferences((s) => lockedOff(s.prefs));

  useEffect(() => {
    void api.listTeams().then((teams) => setServers(teamServers(teams)), () => {});
  }, []);

  useEffect(() => {
    const invite = input.kind === "link" ? input.link : input.kind === "code" ? input.code : null;
    if (!invite) return setPreview(null);
    let current = true;
    void api.parseInvite(invite).then((p) => current && setPreview(p), () => {});
    return () => {
      current = false;
    };
  }, [input]);

  /** Wait to be let in; then open the project, or, let in to a whole server, show its list. */
  const waitIn = async (asking: Promise<JoinStatus>, to: string, opens: Opens) => {
    setBusy(true);
    setError(null);
    try {
      const status = await asking;
      // Joining turned shared projects on, if they weren't.
      void usePreferences.getState().reload();
      setStep({ kind: "waiting", code: status.code, to });
      const runner = await api.awaitAdmission(status.runner);
      await useWorkspace.getState().load();
      if (opens.kind === "server") {
        setLetIn((n) => n + 1);
        setStep({ kind: "form" });
        return;
      }
      const opened = opens.kind === "project" ? opens.project : runner.projects?.at(-1)?.id;
      if (opened) useTabs.getState().openProject(opened);
      onClose();
    } catch (err) {
      setStep((s) => (s.kind === "waiting" ? { kind: "refused", message: errorLine(err) } : s));
      setError(errorLine(err));
    } finally {
      setBusy(false);
    }
  };

  const joinByInvite = () => {
    const address = codeAddress(input, typedAddress);
    const invite = input.kind === "link" ? input.link : input.kind === "code" ? input.code : "";
    const server = address ? serverAt(address, servers) : null;
    void waitIn(api.joinProject(invite, name.trim(), address), readCodeTo(preview, server), { kind: "invite" });
  };

  const host = preview?.hostName ?? "their computer";
  const pasted = input.kind !== "empty";

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{preview?.projectName ? `Join ${preview.projectName}` : "Join a project"}</DialogTitle>
        </DialogHeader>
        {step.kind === "waiting" ? (
          <div className="flex flex-col items-center gap-4 py-8 text-sm text-muted-foreground">
            <span>Read this code to {step.to}</span>
            <span className="selectable font-mono text-5xl tracking-widest text-foreground tabular-nums">{step.code}</span>
            <span>Waiting to be let in…</span>
          </div>
        ) : step.kind === "refused" ? (
          <p className="py-4 text-sm">{step.message}</p>
        ) : locked ? (
          <p className="py-4 text-sm">{LOCKED_OFF_LINE}</p>
        ) : (
          <div className="flex flex-col gap-4 text-sm">
            <Input autoFocus placeholder="Paste an invite link or code" value={text} onChange={(e) => setText(e.target.value)} className="h-8" />
            {input.kind === "unknown" && <p className="text-muted-foreground">That isn't an invite link or code.</p>}
            {preview?.problem ? (
              <p>{inviteProblemLine(preview.problem, preview.inviter)}</p>
            ) : (
              preview && (
                <div className="grid grid-cols-[7rem_1fr] gap-x-4 gap-y-2">
                  {invitedLine(preview) && <p className="col-span-2">{invitedLine(preview)}</p>}
                  {preview.byCode ? (
                    <>
                      {input.kind === "code" && !input.address && (
                        <>
                          <label htmlFor="join-address" className="text-muted-foreground">
                            Address
                          </label>
                          <Input id="join-address" placeholder="wss://…" value={typedAddress} onChange={(e) => setTypedAddress(e.target.value)} className="h-8" />
                        </>
                      )}
                      {!checkedInAdvance(input, typedAddress, servers) && (
                        <p className="col-span-2 text-muted-foreground">
                          Muon couldn't check this computer in advance. Compare the code on the next screen with the person who invited you.
                        </p>
                      )}
                    </>
                  ) : (
                    <>
                      <span className="text-muted-foreground">Computer</span>
                      <span className="flex flex-col">
                        {host}
                        <span className="selectable font-mono text-xs text-muted-foreground">{preview.fingerprint}</span>
                      </span>
                    </>
                  )}
                  {preview.role && (
                    <>
                      <span className="text-muted-foreground">You can</span>
                      <span className="flex flex-col">
                        {youCanLines(preview.role, host).map((line) => (
                          <span key={line}>{line}</span>
                        ))}
                      </span>
                    </>
                  )}
                  {preview.expires !== undefined && (
                    <>
                      <span className="text-muted-foreground">Expires</span>
                      <span>{whenLabel(preview.expires, Date.now())}</span>
                    </>
                  )}
                </div>
              )
            )}
            <div className="grid grid-cols-[7rem_1fr] items-center gap-x-4">
              <label htmlFor="join-name" className="text-muted-foreground">
                Your name
              </label>
              <Input id="join-name" value={name} onChange={(e) => setName(e.target.value)} className="h-8" />
            </div>
            {!pasted && <SignInRows className="-mx-3 border-t pt-2" />}
            {!pasted &&
              servers.map((server) => (
                <ServerList
                  key={`${server.url}#${letIn}`}
                  server={server}
                  busy={busy}
                  name={name}
                  onAsk={(project) =>
                    void waitIn(api.requestJoin(server, project, name.trim()), readCodeTo(null, server), project ? { kind: "project", project } : { kind: "server" })
                  }
                />
              ))}
          </div>
        )}
        {error && step.kind === "form" && <p className="selectable text-sm text-status-failed">{error}</p>}
        <DialogFooter>
          <Button variant="ghost" onClick={onClose}>
            {step.kind === "form" ? "Cancel" : "Close"}
          </Button>
          {step.kind === "form" && pasted && !locked && (
            <Button disabled={!canJoin(input, preview, name, typedAddress, busy)} onClick={joinByInvite}>
              Join
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** One team server: the projects it lists for you, or a way to be let in to it first. */
function ServerList({ server, busy, name, onAsk }: { server: TeamServer; busy: boolean; name: string; onAsk: (project: ProjectId | null) => void }) {
  const [directory, setDirectory] = useState<TeamDirectory | null>(null);
  const [unreachable, setUnreachable] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    api.teamDirectory(server).then(
      (found) => current && setDirectory(found),
      (err) => current && setUnreachable(errorLine(err)),
    );
    return () => {
      current = false;
    };
  }, [server]);

  const line = unreachable ?? (directory ? directoryLine(directory) : "Checking…");
  return (
    <section className="flex flex-col gap-1.5 border-t pt-3">
      <h3 className="font-medium">{server.name}</h3>
      {directory?.projects.map((project) => (
        <div key={project.id} className="flex items-center gap-3">
          <span className="min-w-0 flex-1">
            {project.name}
            {project.description && <span className="ml-2 text-muted-foreground">{project.description}</span>}
          </span>
          <Button size="xs" variant="outline" disabled={busy} onClick={() => onAsk(project.id)}>
            Join
          </Button>
        </div>
      ))}
      {line && (
        <div className="flex items-center gap-3 text-muted-foreground">
          <span className="min-w-0 flex-1">{line}</span>
          {directory && !directory.member && !directory.waiting && (
            <Button size="xs" variant="outline" disabled={busy || !name.trim()} onClick={() => onAsk(null)}>
              Ask to join
            </Button>
          )}
        </div>
      )}
    </section>
  );
}
