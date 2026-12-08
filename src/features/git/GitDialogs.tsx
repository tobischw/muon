import { useState, type FormEvent } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { MergeFirstDialog } from "@/features/merging/MergeFirstDialog";
import { MergeReminders } from "@/features/merging/MergeReminders";
import { MergeThreadDialog } from "@/features/merging/MergeThreadDialog";
import { newThreadOptions } from "@/features/project/default-model";
import { openAgent } from "@/features/workspace/open";
import { useLoad } from "@/hooks/use-load";
import { api } from "@/lib/api";
import type { AgentId, CreateBranchOutcome } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import { branchNameProblem, suggestBranchName, takenNames } from "./branch-name";
import { createdMessage, existsMessage } from "./create-branch";
import { closeCreateBranch, closeNewThread, useGitDialogs } from "./dialogs";

/** The Git dialogs, mounted once for the whole app, with merging's dialogs and its reminders. */
export function GitDialogs() {
  const createBranch = useGitDialogs((s) => s.createBranch);
  const newThread = useGitDialogs((s) => s.newThread);
  return (
    <>
      {createBranch && <CreateBranchDialog key={createBranch.threadId} threadId={createBranch.threadId} name={createBranch.name} />}
      {newThread && <NewThreadDialog key={`${newThread.projectId}:${newThread.base}`} projectId={newThread.projectId} base={newThread.base} />}
      <MergeFirstDialog />
      <MergeThreadDialog />
      <MergeReminders />
    </>
  );
}

type Exists = Extract<CreateBranchOutcome, { kind: "exists" }>;

/**
 * Names the thread's latest commit and pushes it to origin, makes it a local branch, or both.
 * Nothing is checked out; the Push button is the user's go-ahead to publish it.
 */
function CreateBranchDialog({ threadId, name: given }: { threadId: AgentId; name?: string }) {
  const info = useAgents((s) => s.agents[threadId]?.info);
  const branches = useLoad(info ? `branches:${info.projectId}` : null, () => api.gitBranches(info!.projectId));
  // Steps past names already taken once they're known; without them the engine still refuses a taken one.
  const taken = branches.status === "ready" ? takenNames(branches.data.branches.map((b) => b.name)) : [];
  const suggested = given ?? (branches.status === "loading" ? null : suggestBranchName(info?.title ?? "", taken));
  const [edited, setEdited] = useState<string | null>(null);
  const name = edited ?? suggested ?? "";
  const [push, setPush] = useState(true);
  const [local, setLocal] = useState(false);
  const [exists, setExists] = useState<Exists | null>(null);
  const [busy, setBusy] = useState(false);
  const problem = name ? branchNameProblem(name) : null;

  const create = async (moveExisting: boolean) => {
    setBusy(true);
    try {
      const outcome = await api.createBranch(threadId, { name: name.trim(), push, local, moveExisting });
      if (outcome.kind === "exists") return setExists(outcome);
      toast.success(createdMessage(outcome));
      closeCreateBranch({ name: outcome.name, remote: outcome.pushedTo ?? null, local: outcome.local });
    } catch (err) {
      toast.error("Couldn't create the branch", { description: String(err) });
    } finally {
      setBusy(false);
    }
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!problem && name.trim() && (push || local)) void create(false);
  };

  return (
    <Dialog open onOpenChange={(open) => !open && closeCreateBranch(null)}>
      <DialogContent>
        <form onSubmit={submit} className="contents">
          <DialogHeader>
            <DialogTitle>Create branch</DialogTitle>
            <DialogDescription>
              From the latest commit of {info ? `“${info.title}”` : "this thread"}. Nothing is checked out.
            </DialogDescription>
          </DialogHeader>
          <div className="flex flex-col gap-3">
            <Input
              aria-label="Branch name"
              value={name}
              onChange={(e) => {
                setEdited(e.target.value);
                setExists(null);
              }}
              aria-invalid={Boolean(problem) || undefined}
              placeholder={suggested === null ? "Loading…" : "feature/name"}
              spellCheck={false}
              autoFocus
              className="font-mono"
            />
            {problem && <p className="text-sm text-status-failed">{problem}</p>}
            <label className="flex items-center gap-2 text-sm">
              <input type="checkbox" checked={push} onChange={(e) => (setPush(e.target.checked), setExists(null))} className="size-3.5 accent-foreground" />
              Push to origin
            </label>
            <label className="flex items-center gap-2 text-sm">
              <input type="checkbox" checked={local} onChange={(e) => (setLocal(e.target.checked), setExists(null))} className="size-3.5 accent-foreground" />
              Also make it on this Mac
            </label>
            {push && <p className="text-sm text-muted-foreground">Pushing shares it with everyone who can see origin.</p>}
            {exists && <p className="text-sm">{existsMessage(name.trim(), exists)}</p>}
          </div>
          <DialogFooter>
            <Button type="button" variant="ghost" onClick={() => closeCreateBranch(null)}>
              Cancel
            </Button>
            {exists?.movable ? (
              <Button type="button" onClick={() => void create(true)} disabled={busy}>
                Move it
              </Button>
            ) : (
              <Button type="submit" disabled={busy || Boolean(problem) || !name.trim() || !(push || local) || Boolean(exists)}>
                {push ? "Push" : "Create"}
              </Button>
            )}
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** The first message of a thread whose worktree starts at `base`. */
function NewThreadDialog({ projectId, base }: { projectId: string; base: string }) {
  const defaults = useWorkspace((s) => s.settings?.defaults);
  const project = useWorkspace((s) => s.projects.find((p) => p.id === projectId));
  const models = useWorkspace((s) => s.models);
  const [prompt, setPrompt] = useState("");
  const [busy, setBusy] = useState(false);

  const start = async (e: FormEvent) => {
    e.preventDefault();
    if (!defaults || !prompt.trim()) return;
    setBusy(true);
    try {
      const threadId = await api.createThreadFrom(projectId, prompt.trim(), newThreadOptions(defaults, project, models), base);
      closeNewThread();
      openAgent(threadId, { keep: true });
    } catch (err) {
      toast.error("Couldn't start the thread", { description: String(err) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => !open && closeNewThread()}>
      <DialogContent>
        <form onSubmit={(e) => void start(e)} className="contents">
          <DialogHeader>
            <DialogTitle>New thread from {base}</DialogTitle>
            <DialogDescription>It works on its own branch, starting where {base} is now.</DialogDescription>
          </DialogHeader>
          <Textarea
            aria-label="First message"
            value={prompt}
            onChange={(e) => setPrompt(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) void start(e);
            }}
            placeholder="What should it do?"
            autoFocus
            className="min-h-24"
          />
          <DialogFooter>
            <Button type="button" variant="ghost" onClick={closeNewThread}>
              Cancel
            </Button>
            <Button type="submit" disabled={busy || !prompt.trim() || !defaults}>
              Start thread
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
