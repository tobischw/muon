import { useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { addFormProblem } from "./runners";
import { addRunner } from "./store";

const DEFAULT_URL = "http://127.0.0.1:7390";

/** "Add runner": name, URL and the token `muon-runner pair-token` printed. The engine checks both before saving. */
export function AddRunner() {
  const [open, setOpen] = useState(false);
  const [name, setName] = useState("");
  const [url, setUrl] = useState(DEFAULT_URL);
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const reset = () => {
    setOpen(false);
    setName("");
    setUrl(DEFAULT_URL);
    setToken("");
    setError(null);
  };
  const add = async () => {
    const problem = addFormProblem(url, token);
    if (problem) return setError(problem);
    setBusy(true);
    setError(null);
    try {
      const runner = await addRunner(name, url, token);
      toast.success(`Added ${runner.name}`);
      reset();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  if (!open) {
    return (
      <button
        type="button"
        onClick={() => setOpen(true)}
        className="self-start py-2 text-sm text-muted-foreground underline-offset-2 hover:text-foreground hover:underline"
      >
        Add runner…
      </button>
    );
  }
  return (
    <form
      className="mt-2 flex flex-col gap-3 rounded-md border p-3"
      onSubmit={(e) => {
        e.preventDefault();
        void add();
      }}
      onKeyDown={(e) => e.key === "Escape" && reset()}
      data-consumes-escape=""
    >
      <div className="flex flex-col gap-1 text-sm text-muted-foreground">
        <p>
          On the runner machine, run <code className="selectable font-mono text-foreground">muon-runner pair-token --name &lt;name&gt;</code>{" "}
          with a name for this Mac, and paste the token it prints.
        </p>
        <p>
          The runner listens on localhost. Reach it through an SSH tunnel (
          <code className="selectable font-mono text-foreground">ssh -L 7390:127.0.0.1:7390 host</code>) or Tailscale.
        </p>
      </div>
      <div className="grid grid-cols-[5rem_1fr] items-center gap-x-3 gap-y-2 text-sm">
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
        <p role="alert" className="selectable text-sm text-status-failed">
          {error}
        </p>
      )}
      <div className="flex items-center gap-2">
        <Button type="submit" size="sm" disabled={busy}>
          {busy ? "Connecting…" : "Add"}
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={reset}>
          Cancel
        </Button>
        <span className="text-xs text-muted-foreground">The token is kept with your keys, not in settings.json.</span>
      </div>
    </form>
  );
}
