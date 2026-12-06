import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { usePreferences } from "@/features/preferences/store";
import { useTabs } from "@/features/workspace/tabs-store";
import { api } from "@/lib/api";
import type { InvitePreview, JoinStatus } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";
import { inviteProblemLine, invitedLine, isInviteLink, whenLabel, youCanLines } from "./invites";

type Step = { kind: "form" } | { kind: "waiting"; status: JoinStatus } | { kind: "refused"; message: string };

/** Join a project someone shared: paste a link (or a code and address), check, wait to be let in (ux §4). */
export function JoinDialog({ invite: opened, onClose }: { invite?: string; onClose: () => void }) {
  const [invite, setInvite] = useState(opened ?? "");
  const [address, setAddress] = useState("");
  const [name, setName] = useState("");
  const [preview, setPreview] = useState<InvitePreview | null>(null);
  const [step, setStep] = useState<Step>({ kind: "form" });
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    const text = invite.trim();
    if (!text) return setPreview(null);
    let current = true;
    void api.parseInvite(text).then((p) => current && setPreview(p), () => {});
    return () => {
      current = false;
    };
  }, [invite]);

  const join = async () => {
    setBusy(true);
    setError(null);
    try {
      const status = await api.joinProject(invite.trim(), name.trim(), preview?.byCode ? address.trim() : null);
      // Joining turned shared projects on, if they weren't.
      void usePreferences.getState().reload();
      setStep({ kind: "waiting", status });
      const runner = await api.awaitAdmission(status.runner);
      await useWorkspace.getState().load();
      const project = runner.projects?.at(-1);
      if (project) useTabs.getState().openProject(project.id);
      onClose();
    } catch (err) {
      setStep((s) => (s.kind === "waiting" ? { kind: "refused", message: String(err) } : s));
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const inviter = preview?.inviter ?? "the person who invited you";
  const host = preview?.hostName ?? "their computer";
  const ready = !!preview && !preview.problem && name.trim().length > 0 && (!preview.byCode || address.trim().length > 0) && !busy;

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{preview?.projectName ? `Join ${preview.projectName}` : "Join a project"}</DialogTitle>
        </DialogHeader>
        {step.kind === "waiting" ? (
          <div className="flex flex-col items-center gap-3 py-6 text-sm text-muted-foreground">
            <span>Read this code to {inviter}</span>
            <span className="selectable font-mono text-4xl tracking-widest text-foreground tabular-nums">{step.status.code}</span>
            <span>Waiting for {inviter} to let you in…</span>
          </div>
        ) : step.kind === "refused" ? (
          <p className="py-4 text-sm">{step.message}</p>
        ) : (
          <div className="flex flex-col gap-4 text-sm">
            <Input autoFocus placeholder="Paste an invite link or code" value={invite} onChange={(e) => setInvite(e.target.value)} className="h-8" />
            {preview?.problem ? (
              <p>{inviteProblemLine(preview.problem, preview.inviter)}</p>
            ) : (
              preview && (
                <div className="grid grid-cols-[7rem_1fr] gap-x-4 gap-y-2">
                  {invitedLine(preview) && <p className="col-span-2">{invitedLine(preview)}</p>}
                  {preview.byCode ? (
                    <>
                      <label htmlFor="join-address" className="text-muted-foreground">
                        Address
                      </label>
                      <Input id="join-address" placeholder="wss://…" value={address} onChange={(e) => setAddress(e.target.value)} className="h-8" />
                      <p className="col-span-2 text-muted-foreground">
                        Muon couldn't check this computer in advance. Compare the code on the next screen with the person who invited you.
                      </p>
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
            {preview && !preview.problem && (
              <div className="grid grid-cols-[7rem_1fr] items-center gap-x-4">
                <label htmlFor="join-name" className="text-muted-foreground">
                  Your name
                </label>
                <Input id="join-name" value={name} onChange={(e) => setName(e.target.value)} className="h-8" />
              </div>
            )}
            {!preview && invite.trim() && !isInviteLink(invite) && <p className="text-muted-foreground">Checking…</p>}
          </div>
        )}
        {error && step.kind === "form" && <p className="selectable text-sm text-status-failed">{error}</p>}
        <DialogFooter>
          <Button variant="ghost" onClick={onClose}>
            {step.kind === "form" ? "Cancel" : "Close"}
          </Button>
          {step.kind === "form" && (
            <Button disabled={!ready} onClick={() => void join()}>
              Join
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
