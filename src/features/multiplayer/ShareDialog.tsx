import { useEffect, useMemo, useState } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { api } from "@/lib/api";
import { copyText } from "@/lib/os";
import { openPreferencesAt } from "@/features/preferences/host";
import { usePreferences } from "@/features/preferences/store";
import { useExtensions } from "@/features/extensions/store";
import type { CreatedInvite, ProjectId, SharingPreset, TeamInfo } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";
import { firstShareNote } from "./invites";
import { reachableThrough } from "./reach";
import { applyPreset, initialForm, orderPresets, type ShareForm, shareSettings, teamDefaults } from "./share-presets";
import { AdjustFields, PresetList } from "./SharePresets";
import { useComputer } from "./use-people";

const NO_PRESETS: SharingPreset[] = [];

/** Share one of this Mac's projects: a preset, or who, with what role, until when, on whose keys (ux §3). */
export function ShareDialog({ projectId, onClose }: { projectId: ProjectId; onClose: () => void }) {
  const name = useWorkspace((s) => s.projects.find((p) => p.id === projectId)?.name ?? "this project");
  // A project nobody shares yet is shared from this Mac first; one already shared just gets an invite.
  const alreadyShared = useComputer(projectId) !== null;
  const [label, setLabel] = useState("");
  const presets = useExtensions((s) => s.contributions?.sharingPresets ?? NO_PRESETS);
  const settings = shareSettings(usePreferences((s) => s.prefs?.values));
  const [teams, setTeams] = useState<TeamInfo[]>([]);
  // Null until a preset is picked or the fields are adjusted.
  const [picked, setPicked] = useState<ShareForm | null>(null);
  const [adjusting, setAdjusting] = useState(false);
  const [addresses, setAddresses] = useState<string[] | null>(null);
  const [invite, setInvite] = useState<CreatedInvite | null>(null);
  const [showCode, setShowCode] = useState(false);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    void api.sharingAddresses().then(setAddresses, () => {});
  }, [invite]);
  useEffect(() => {
    void api.listTeams().then(setTeams, () => {});
  }, []);

  const team = useMemo(() => teamDefaults(teams), [teams]);
  const listed = useMemo(() => orderPresets(presets, teams), [presets, teams]);
  const form = picked ?? initialForm(team, settings);
  const showFields = adjusting || listed.length === 0;
  const adjust = (patch: Partial<ShareForm>) => setPicked({ ...form, ...patch, preset: null });
  const pick = (preset: SharingPreset) => setPicked(applyPreset(preset, team, settings));

  const create = async (): Promise<CreatedInvite | null> => {
    if (invite) return invite;
    setBusy(true);
    setError(null);
    try {
      if (!alreadyShared) {
        await api.shareProject(projectId, form.turns, form.floor, form.turns === "host" ? form.dailyBudget : null);
        // Sharing turned shared projects on, if they weren't.
        void usePreferences.getState().reload();
      }
      const created = await api.createInvite(projectId, form.role, label.trim(), form.expires, form.uses);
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

  const ready = label.trim().length > 0 && (picked !== null || showFields) && !busy;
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
            {listed.length > 0 && !invite && (
              <div className="col-span-2 flex flex-col gap-1">
                <PresetList presets={listed} selected={picked?.preset ?? null} onPick={pick} />
                {!adjusting && (
                  <button type="button" className="self-start text-muted-foreground underline underline-offset-2 hover:text-foreground" onClick={() => setAdjusting(true)}>
                    Adjust
                  </button>
                )}
              </div>
            )}
            {showFields && <AdjustFields form={form} onChange={adjust} firstShare={!alreadyShared} />}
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
            {firstShareNote(name, form.turns).map((line) => (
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
