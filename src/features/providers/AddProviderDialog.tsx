import { lazy, Suspense, useEffect, useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { api } from "@/lib/api";
import { useProviders } from "./store";

const ProviderJsonEditor = lazy(() => import("./ProviderJsonEditor"));

/** Paste or write a provider file and install it. Mounted only while open. */
export function AddProviderDialog({ onClose }: { onClose: () => void }) {
  const install = useProviders((s) => s.install);
  // Null until the template arrives, so the editor is created with it.
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [installing, setInstalling] = useState(false);

  useEffect(() => {
    api.providerTemplate().then(setText, (err: unknown) => {
      setText("");
      setError(`Couldn't load the template: ${String(err)}`);
    });
  }, []);

  const submit = async () => {
    if (!text?.trim() || installing) return;
    setInstalling(true);
    try {
      const provider = await install(text);
      toast.success(`${provider.name} installed`);
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setInstalling(false);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="flex h-[min(40rem,85vh)] flex-col sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>Add provider</DialogTitle>
          <DialogDescription>One JSON file per provider, saved to ~/.muon/providers.</DialogDescription>
        </DialogHeader>
        <div className="min-h-0 flex-1 overflow-hidden rounded-md border">
          {text !== null && (
            <Suspense fallback={null}>
              <ProviderJsonEditor initial={text} onChange={setText} onSubmit={() => void submit()} />
            </Suspense>
          )}
        </div>
        {error && (
          <p role="alert" className="selectable max-h-24 overflow-y-auto text-sm break-words text-destructive">
            {error}
          </p>
        )}
        <DialogFooter>
          <Button variant="ghost" onClick={onClose} disabled={installing}>
            Cancel
          </Button>
          <Button onClick={() => void submit()} disabled={!text?.trim() || installing}>
            Install
            <kbd className="font-mono text-[11px] opacity-60">⌘↵</kbd>
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
