import { useEffect, useState } from "react";
import { toast } from "sonner";
import { PROTOCOL } from "virtual:muon-protocol";
import { Button } from "@/components/ui/button";
import { api } from "@/lib/api";
import { checkEngine, staleEngineMessage, type EngineCheck } from "./handshake";

/** One quiet line under the title bar when the engine is older than this UI. Checked on every load, ⌘R included. */
export function StaleEngineBanner() {
  const [check, setCheck] = useState<EngineCheck | null>(null);

  useEffect(() => {
    let live = true;
    void checkEngine(PROTOCOL, api.engineInfo).then((result) => live && setCheck(result));
    return () => {
      live = false;
    };
  }, []);

  if (check?.kind !== "stale") return null;
  const restart = () => api.restartApp().catch((err) => toast.error("Couldn't restart", { description: String(err) }));
  return (
    <div role="status" className="flex h-9 shrink-0 items-center justify-center gap-3 border-b px-4 text-sm text-muted-foreground">
      <span>{staleEngineMessage(check.canRestart)}</span>
      {check.canRestart && (
        <Button size="xs" variant="outline" onClick={restart}>
          Restart
        </Button>
      )}
    </div>
  );
}
