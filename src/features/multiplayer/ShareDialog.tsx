import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { api } from "@/lib/api";
import { copyText } from "@/lib/os";
import { openPreferencesAt } from "@/features/preferences/host";
import { usePreferences } from "@/features/preferences/store";
import type { CreatedInvite, ProjectId, Role, TurnMode } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";
import { Choice } from "./Choice";
import { DEFAULT_EXPIRY, EXPIRY_OPTIONS, firstShareNote, TURN_MODE_LABEL } from "./invites";
import { INVITE_ROLES, ROLE_LABEL, ROLE_LINE } from "./people";
import { reachableThrough } from "./reach";
import { useComputer } from "./use-people";

const ROLE_OPTIONS = INVITE_ROLES.map((value) => ({ value, label: ROLE_LABEL[value] }));
const EXPIRY_CHOICES = EXPIRY_OPTIONS.map((o) => ({ value: String(o.ms), label: o.label }));
const TURN_CHOICES = (["members", "host"] as const).map((value) => ({ value, label: TURN_MODE_LABEL[value] }));

/** Share one of this Mac's projects: who, with what role, until when, on whose keys (ux §3). */
export function ShareDialog({ projectId, onClose }: { projectId: ProjectId; onClose: () => void }) {
  const name = useWorkspace((s) => s.projects.find((p) => p.id === projectId)?.name ?? "this project");
  // A project nobody shares yet is shared from this Mac first; one already shared just gets an invite.
  const alreadyShared = useComputer(projectId) !== null;
  const [label, setLabel] = useState("");
  const [role, setRole] = useState<Role>("viewer");
  const [expires, setExpires] = useState(String(DEFAULT_EXPIRY));
  const [turns, setTurns] = useState<TurnMode>("members");
  const [addresses, setAddresses] = useState<string[] | null>(null);
  const [invite, setInvite] = useState<CreatedInvite | null>(null);
  const [showCode, setShowCode] = useState(false);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    void api.sharingAddresses().then(setAddresses, () => {});
  }, [invite]);

  const create = async (): Promise<CreatedInvite | null> => {
    if (invite) return invite;
    setBusy(true);
    setError(null);
    try {
      if (!alreadyShared) {
        await api.shareProject(projectId, turns);
        // Sharing turned shared projects on, if they weren't.
        void usePreferences.getState().reload();
      }
      const created = await api.createInvite(projectId, role, label.trim(), Number(expires));
      setInvite(created);
      return created;
    } catch (err) {
      setError(String(err));
      return null;
    } finally {
      setBusy(false);
    }
  };

  const copyLink = async () => {
    const created = await create();
    if (!created) return;
    copyText(created.link);
    setCopied(true);
  };

  const ready = label.trim().length > 0 && !busy;
  const address = addresses?.[0] ?? null;
  const through = addresses && reachableThrough(addresses);
  const setUpRelay = () => {
    onClose();
    openPreferencesAt("Multiplayer");
  };
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>Share {name}</DialogTitle>
        </DialogHeader>
        {showCode && invite ? (
          <div className="flex flex-col items-center gap-2 py-6">
            <span className="selectable font-mono text-3xl tracking-wider">{invite.code}</span>
            {address && <span className="selectable text-sm text-muted-foreground">{address}</span>}
          </div>
        ) : (
          <div className="grid grid-cols-[7rem_1fr] items-center gap-x-4 gap-y-3 text-sm">
            <label htmlFor="share-label" className="text-muted-foreground">
              Name
            </label>
            <Input id="share-label" autoFocus value={label} onChange={(e) => setLabel(e.target.value)} disabled={!!invite} className="h-8" />
            <span className="text-muted-foreground">Role</span>
            <div className="flex min-w-0 items-center gap-3">
              <Choice label="Role" value={role} options={ROLE_OPTIONS} onChange={setRole} />
              <span className="text-muted-foreground">{ROLE_LINE[role]}</span>
            </div>
            <span className="text-muted-foreground">Expires</span>
            <Choice label="Expires" value={expires} options={EXPIRY_CHOICES} onChange={setExpires} />
            {!alreadyShared && (
              <>
                <span className="text-muted-foreground">Turns use</span>
                <Choice label="Turns use" value={turns} options={TURN_CHOICES} onChange={setTurns} />
              </>
            )}
            <span className="text-muted-foreground">Reachable through</span>
            {through ? (
              <span className="selectable min-w-0 truncate">{through}</span>
            ) : (
              <span className="text-muted-foreground">
                {addresses && (
                  <>
                    Not reachable from other networks yet.{" "}
                    <button type="button" className="underline underline-offset-2 hover:text-foreground" onClick={setUpRelay}>
                      Set up
                    </button>
                  </>
                )}
              </span>
            )}
          </div>
        )}
        {!alreadyShared && !invite && (
          <div className="flex flex-col gap-1 text-sm text-muted-foreground">
            {firstShareNote(name, turns).map((line) => (
              <p key={line}>{line}</p>
            ))}
          </div>
        )}
        {error && <p className="selectable text-sm text-status-failed">{error}</p>}
        <DialogFooter>
          <Button variant="outline" disabled={!ready && !invite} onClick={() => void create().then((c) => c && setShowCode(true))}>
            Show code
          </Button>
          <Button disabled={!ready && !invite} onClick={() => void copyLink()}>
            {copied ? "Copied" : "Copy link"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
