import { useEffect, useState, type FormEvent } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { api } from "@/lib/api";
import type { MarketplaceSourceSummary } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { removeSource, setSourceEnabled } from "./actions";
import { plural, sourceUrlProblem } from "./model";
import { errorMessage, refreshSources, useExtensions } from "./store";
import { useExtensionsView } from "./view";

/**
 * The marketplaces Muon browses. Adding one fetches its index first and then asks once whether to
 * trust it; the engine keeps it disabled until the user says yes.
 */
export function ManageSourcesDialog() {
  const open = useExtensionsView((s) => s.sourcesOpen);
  const sources = useExtensions((s) => s.sources);
  // A source that was added and waits for the trust answer.
  const [pending, setPending] = useState<MarketplaceSourceSummary | null>(null);

  useEffect(() => {
    if (open) void refreshSources();
  }, [open]);

  // Closing during the trust prompt counts as Cancel, so no untrusted source lingers.
  const close = () => {
    if (pending) void removeSource(pending.id);
    setPending(null);
    useExtensionsView.setState({ sourcesOpen: false });
  };

  const trust = async () => {
    if (pending) await setSourceEnabled(pending.id, true);
    setPending(null);
  };

  return (
    <Dialog open={open} onOpenChange={(next) => !next && close()}>
      <DialogContent className="sm:max-w-xl">
        {pending ? (
          <TrustStep source={pending} onTrust={() => void trust()} onCancel={() => {
            void removeSource(pending.id);
            setPending(null);
          }} />
        ) : (
          <>
            <DialogHeader>
              <DialogTitle>Marketplace sources</DialogTitle>
              <DialogDescription>Any site that speaks the open marketplace format can be a source.</DialogDescription>
            </DialogHeader>
            <ul className="flex flex-col divide-y">
              {sources.map((source) => (
                <SourceRow key={source.id} source={source} />
              ))}
            </ul>
            <AddSourceForm onAdded={setPending} />
          </>
        )}
      </DialogContent>
    </Dialog>
  );
}

function SourceRow({ source }: { source: MarketplaceSourceSummary }) {
  const [confirming, setConfirming] = useState(false);
  useEffect(() => {
    if (!confirming) return;
    const timer = setTimeout(() => setConfirming(false), 3000);
    return () => clearTimeout(timer);
  }, [confirming]);

  return (
    <li className="flex items-center gap-3 py-2.5">
      <div className={cn("min-w-0 flex-1", !source.enabled && "opacity-60")}>
        <p className="truncate text-sm font-medium">{source.name}</p>
        <p className="selectable truncate font-mono text-xs text-muted-foreground" title={source.url}>
          {source.url}
        </p>
        {source.error ? (
          <p className="text-xs text-destructive">{source.error}</p>
        ) : (
          source.extensionCount !== null && <p className="text-xs text-muted-foreground">{plural(source.extensionCount, "extension")}</p>
        )}
      </div>
      <Button variant="ghost" size="xs" onClick={() => void setSourceEnabled(source.id, !source.enabled)} className="text-muted-foreground">
        {source.enabled ? "Disable" : "Enable"}
      </Button>
      <Button
        variant={confirming ? "destructive" : "ghost"}
        size="xs"
        onClick={() => (confirming ? void removeSource(source.id) : setConfirming(true))}
        className={cn(!confirming && "text-muted-foreground")}
      >
        {confirming ? "Click to confirm" : "Remove"}
      </Button>
    </li>
  );
}

function AddSourceForm({ onAdded }: { onAdded: (source: MarketplaceSourceSummary) => void }) {
  const [url, setUrl] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const problem = sourceUrlProblem(url);
    if (problem) return setError(problem);
    setAdding(true);
    setError(null);
    try {
      onAdded(await api.addMarketplace(url.trim()));
      setUrl("");
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setAdding(false);
    }
  };

  return (
    <form onSubmit={(e) => void submit(e)} className="flex flex-col gap-1.5">
      <div className="flex gap-2">
        <Input
          value={url}
          onChange={(e) => {
            setUrl(e.target.value);
            setError(null);
          }}
          placeholder="https://example.com/marketplace"
          spellCheck={false}
          aria-label="Source URL"
          aria-invalid={error !== null}
          className="font-mono text-sm"
        />
        <Button type="submit" variant="outline" disabled={!url.trim() || adding}>
          {adding ? "Checking…" : "Add"}
        </Button>
      </div>
      {error && <p className="selectable text-xs text-destructive">{error}</p>}
    </form>
  );
}

function TrustStep({ source, onTrust, onCancel }: { source: MarketplaceSourceSummary; onTrust: () => void; onCancel: () => void }) {
  return (
    <>
      <DialogHeader>
        <DialogTitle>Trust {source.name}?</DialogTitle>
        <DialogDescription>
          Extensions from this source can then be installed. Each install still shows what it can do first.
        </DialogDescription>
      </DialogHeader>
      <div className="flex flex-col gap-0.5 text-sm">
        <code className="selectable font-mono text-xs break-all">{source.url}</code>
        {source.extensionCount !== null && <span className="text-muted-foreground">{plural(source.extensionCount, "extension")}</span>}
      </div>
      <DialogFooter>
        <Button variant="ghost" onClick={onCancel}>
          Cancel
        </Button>
        <Button onClick={onTrust} autoFocus>
          Trust
        </Button>
      </DialogFooter>
    </>
  );
}
