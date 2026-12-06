import { useEffect, useReducer, useState } from "react";
import { Laptop, Server, Users } from "lucide-react";
import { toast } from "sonner";
import { CopyButton } from "@/components/CopyButton";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { openMultiplayerDialog } from "@/features/multiplayer/dialogs";
import { errorLine } from "@/features/multiplayer/join-dialog";
import { usePreferences } from "@/features/preferences/store";
import { useActiveProject } from "@/features/workspace/tabs-store";
import { api } from "@/lib/api";
import type { InvitePreview, JoinStatus, RunnerProfile, RunnerSummary, TeamInfo } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";
import { canAdd, choiceLines, defaultProfile, ownerInviteProblem, reduceAddRunner, setupCommands, START, type AddRunnerChoice } from "./add-runner";
import { closeAddRunner, useAddRunner } from "./add-runner-store";
import { TokenRunnerForm } from "./TokenRunnerForm";

const CHOICE_ICONS: Record<AddRunnerChoice, typeof Server> = { server: Server, team: Users, thisMac: Laptop };

/** "Add a runner", while it's open: Settings → Computers and ⌘K open it. */
export function AddRunnerDialog() {
  const open = useAddRunner((s) => s.open);
  return open ? <AddRunner /> : null;
}

/** A server you control, your team's server, or this Mac: one way in to each (docs/remote-runners.md §15). */
function AddRunner() {
  const [step, dispatch] = useReducer(reduceAddRunner, START);
  const [teams, setTeams] = useState<TeamInfo[]>([]);

  useEffect(() => {
    void api.listTeams().then(setTeams, () => {});
  }, []);

  // A team's servers and the links teams hand out are in Join a project: one list, not two.
  useEffect(() => {
    if (step.kind !== "join") return;
    closeAddRunner();
    openMultiplayerDialog({ kind: "join" });
  }, [step.kind]);

  const added = (runner: RunnerSummary) => {
    toast.success(`Added ${runner.name}`);
    dispatch({ type: "added", runner });
  };

  const title = step.kind === "server" ? "A server I control" : step.kind === "older" ? "An older runner" : step.kind === "thisMac" ? "This Mac" : "Add a runner";
  return (
    <Dialog open onOpenChange={(open) => !open && closeAddRunner()}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
        </DialogHeader>
        {step.kind === "choose" && (
          <div className="flex flex-col">
            {choiceLines(teams).map(({ choice, title, line }) => {
              const Icon = CHOICE_ICONS[choice];
              return (
                <button
                  key={choice}
                  type="button"
                  onClick={() => dispatch({ type: "choose", choice })}
                  className="flex items-start gap-3 rounded-md px-2 py-2.5 text-left hover:bg-accent"
                >
                  <Icon className="mt-0.5 size-4 shrink-0 text-muted-foreground" />
                  <span className="flex flex-col">
                    <span className="font-medium">{title}</span>
                    <span className="text-sm text-muted-foreground">{line}</span>
                  </span>
                </button>
              );
            })}
          </div>
        )}
        {step.kind === "server" && (
          <ServerStep onBack={() => dispatch({ type: "back" })} onOlder={() => dispatch({ type: "older" })} onRedeemed={(status, to) => dispatch({ type: "redeemed", status, to })} />
        )}
        {step.kind === "older" && <TokenRunnerForm onAdded={added} onBack={() => dispatch({ type: "back" })} />}
        {step.kind === "thisMac" && <ThisMacStep onBack={() => dispatch({ type: "back" })} />}
        {step.kind === "waiting" && <Waiting code={step.code} runner={step.runner} to={step.to} onAdded={added} onFailed={(message) => dispatch({ type: "failed", message })} />}
        {step.kind === "added" && <Added runner={step.runner} />}
        {step.kind === "refused" && (
          <>
            <p className="py-4 text-sm">{step.message}</p>
            <DialogFooter>
              <Button variant="ghost" onClick={() => dispatch({ type: "back" })}>
                Back
              </Button>
            </DialogFooter>
          </>
        )}
      </DialogContent>
    </Dialog>
  );
}

interface ServerStepProps {
  onBack: () => void;
  onOlder: () => void;
  onRedeemed: (status: JoinStatus, to: string) => void;
}

/** The commands to run on the server, then the link `muon-runner up` printed. */
function ServerStep({ onBack, onOlder, onRedeemed }: ServerStepProps) {
  const [profiles, setProfiles] = useState<RunnerProfile[]>([]);
  const [profileId, setProfileId] = useState<string | null>(null);
  const [link, setLink] = useState("");
  const [name, setName] = useState("My Mac");
  const [preview, setPreview] = useState<InvitePreview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    void api.listRunnerProfiles().then((found) => {
      setProfiles(found);
      setProfileId(defaultProfile(found)?.id ?? null);
    }, () => {});
  }, []);

  useEffect(() => {
    const text = link.trim();
    if (!text) return setPreview(null);
    let current = true;
    void api.parseInvite(text).then((p) => current && setPreview(p), () => {});
    return () => {
      current = false;
    };
  }, [link]);

  const profile = profiles.find((p) => p.id === profileId) ?? null;
  const [install, up] = setupCommands(profile);
  const problem = ownerInviteProblem(preview);

  const add = async () => {
    setBusy(true);
    setError(null);
    try {
      const status = await api.joinProject(link.trim(), name.trim());
      // Adding a runner this way turned shared projects on, if they weren't.
      void usePreferences.getState().reload();
      onRedeemed(status, preview?.hostName ?? "the server");
    } catch (err) {
      setError(errorLine(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex flex-col gap-4 text-sm">
      <Command label="On the server, install muon-runner" text={install} />
      {profiles.length > 0 && (
        <label className="flex flex-col gap-1">
          <span className="text-muted-foreground">What it's for</span>
          <select
            value={profileId ?? ""}
            onChange={(e) => setProfileId(e.target.value || null)}
            className="h-8 rounded-md border bg-transparent px-2 text-sm text-foreground"
          >
            {profiles.map((p) => (
              <option key={p.id} value={p.id}>
                {p.title}
              </option>
            ))}
            <option value="">Decide on the server</option>
          </select>
          {profile && <span className="text-muted-foreground">{profile.description}</span>}
        </label>
      )}
      <Command label="Then set it up" text={up} />
      <div className="flex flex-col gap-1">
        <label htmlFor="runner-invite" className="text-muted-foreground">
          Paste the link it prints
        </label>
        <Input id="runner-invite" autoFocus placeholder="muon://join#…" value={link} onChange={(e) => setLink(e.target.value)} className="h-8 font-mono" />
        {problem ? (
          <span>{problem}</span>
        ) : (
          preview?.hostName && (
            <span className="text-muted-foreground">
              {preview.hostName} <span className="selectable font-mono text-xs">{preview.fingerprint}</span>
            </span>
          )
        )}
      </div>
      <div className="grid grid-cols-[7rem_1fr] items-center gap-x-4">
        <label htmlFor="runner-device" className="text-muted-foreground">
          Name this Mac
        </label>
        <Input id="runner-device" value={name} onChange={(e) => setName(e.target.value)} className="h-8" />
      </div>
      {error && <p className="selectable text-status-failed">{error}</p>}
      <DialogFooter className="sm:justify-between">
        <Button variant="link" className="px-0 text-muted-foreground" onClick={onOlder}>
          Older runners
        </Button>
        <div className="flex gap-2">
          <Button variant="ghost" onClick={onBack}>
            Back
          </Button>
          <Button disabled={!canAdd(preview, name, busy)} onClick={() => void add()}>
            Add
          </Button>
        </div>
      </DialogFooter>
    </div>
  );
}

function Command({ label, text }: { label: string; text: string }) {
  return (
    <div className="flex flex-col gap-1">
      <span className="text-muted-foreground">{label}</span>
      <div className="flex items-start gap-2 rounded-md border px-2 py-1.5">
        <code className="selectable min-w-0 flex-1 font-mono text-xs break-all">{text}</code>
        <CopyButton text={text} label="Copy" />
      </div>
    </div>
  );
}

/** The code to compare with the one `up` shows, until the runner lets this Mac in. */
function Waiting({ code, runner, to, onAdded, onFailed }: { code: string; runner: string; to: string; onAdded: (runner: RunnerSummary) => void; onFailed: (message: string) => void }) {
  useEffect(() => {
    let current = true;
    api.awaitAdmission(runner).then(
      async (summary) => {
        await useWorkspace.getState().load();
        if (current) onAdded(summary);
      },
      (err) => current && onFailed(errorLine(err)),
    );
    return () => {
      current = false;
    };
    // Waits once per redeemed invite; the callbacks only move the dialog on.
  }, [runner]);
  return (
    <div className="flex flex-col items-center gap-4 py-8 text-sm text-muted-foreground">
      <span>Check that {to} shows this code</span>
      <span className="selectable font-mono text-5xl tracking-widest text-foreground tabular-nums">{code}</span>
      <span>Waiting for {to} to let this Mac in…</span>
    </div>
  );
}

function Added({ runner }: { runner: RunnerSummary }) {
  const projects = runner.projects?.map((p) => p.name) ?? [];
  return (
    <>
      <div className="flex flex-col gap-1 py-2 text-sm">
        <p>{runner.name} is one of your computers now.</p>
        <p className="text-muted-foreground">
          {projects.length > 0 ? `Its projects: ${projects.join(", ")}.` : "Clone repositories into its projects folder; they show up here within a minute."}
        </p>
      </div>
      <DialogFooter>
        <Button onClick={closeAddRunner}>Done</Button>
      </DialogFooter>
    </>
  );
}

/** This Mac can be a host too: sharing a project is how. */
function ThisMacStep({ onBack }: { onBack: () => void }) {
  const projectId = useActiveProject();
  const project = useWorkspace((s) => s.projects.find((p) => p.id === projectId && p.path !== ""));
  const share = () => {
    if (!project) return;
    closeAddRunner();
    openMultiplayerDialog({ kind: "share", projectId: project.id });
  };
  return (
    <>
      <div className="flex flex-col gap-2 text-sm">
        <p>This Mac already runs your threads. To let others work on one of its projects, share the project: they join it here, and it runs while Muon is open.</p>
        <p className="text-muted-foreground">For work that keeps going while this Mac sleeps, add a server instead.</p>
      </div>
      <DialogFooter>
        <Button variant="ghost" onClick={onBack}>
          Back
        </Button>
        {project && <Button onClick={share}>Share {project.name}…</Button>}
      </DialogFooter>
    </>
  );
}
