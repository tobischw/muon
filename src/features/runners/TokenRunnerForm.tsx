import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import type { RunnerSummary } from "@/lib/protocol";
import { addFormProblem } from "./runners";
import { addRunner } from "./store";

const DEFAULT_URL = "http://127.0.0.1:7390";

/**
 * An older runner, paired over HTTP with the token `muon-runner pair-token` printed. Kept because
 * it's the one way to run this Mac's projects on a runner: it carries their code there as git
 * bundles, which invites don't yet. The engine checks the URL and token before saving.
 */
export function TokenRunnerForm({ onAdded, onBack }: { onAdded: (runner: RunnerSummary) => void; onBack: () => void }) {
  const [name, setName] = useState("");
  const [url, setUrl] = useState(DEFAULT_URL);
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const add = async () => {
    const problem = addFormProblem(url, token);
    if (problem) return setError(problem);
    setBusy(true);
    setError(null);
    try {
      onAdded(await addRunner(name, url, token));
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <form
      className="flex flex-col gap-3 text-sm"
      onSubmit={(e) => {
        e.preventDefault();
        void add();
      }}
    >
      <p className="text-muted-foreground">
        On the runner, run <code className="selectable font-mono text-foreground">muon-runner pair-token --name &lt;name&gt;</code> and paste the token it
        prints. Reach it through an SSH tunnel (<code className="selectable font-mono text-foreground">ssh -L 7390:127.0.0.1:7390 host</code>) or Tailscale.
      </p>
      <div className="grid grid-cols-[5rem_1fr] items-center gap-x-3 gap-y-2">
        <label htmlFor="runner-name">Name</label>
        <Input id="runner-name" autoFocus placeholder="Studio" value={name} onChange={(e) => setName(e.target.value)} className="h-8" />
        <label htmlFor="runner-url">URL</label>
        <Input id="runner-url" spellCheck={false} value={url} onChange={(e) => setUrl(e.target.value)} className="h-8 font-mono" />
        <label htmlFor="runner-token">Token</label>
        <Input
          id="runner-token"
          type="password"
          autoComplete="off"
          spellCheck={false}
          value={token}
          onChange={(e) => setToken(e.target.value)}
          className="h-8 font-mono"
        />
      </div>
      {error && (
        <p role="alert" className="selectable text-status-failed">
          {error}
        </p>
      )}
      <div className="flex items-center justify-end gap-2">
        <Button type="button" variant="ghost" onClick={onBack}>
          Back
        </Button>
        <Button type="submit" disabled={busy}>
          {busy ? "Connecting…" : "Add"}
        </Button>
      </div>
    </form>
  );
}
