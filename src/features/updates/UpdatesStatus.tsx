import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { RelativeTime } from "@/components/RelativeTime";
import { Button } from "@/components/ui/button";
import { useAgents } from "@/store/agents-store";
import { canCheck, plainError, restartWarning, statusLine, workingThreadCount } from "./model";
import { AUTOMATIC_CHECKS, checkForUpdates, restartToUpdate, useUpdates } from "./store";

/** Settings → Updates: the running version, the last check's outcome, "Check now" and the restart. */
export function UpdatesStatus() {
  const state = useUpdates();
  const working = useAgents(workingThreadCount);
  const [version, setVersion] = useState<string | null>(null);

  useEffect(() => {
    getVersion().then(setVersion, () => setVersion(null));
  }, []);

  const ready = state.phase === "ready";
  const warning = ready ? restartWarning(working) : null;
  // Automatic checks fail quietly; their errors show here, where someone looking for them will be.
  const error = state.phase === "error" && state.error ? plainError(state.error.message) : null;

  return (
    <div className="flex items-start justify-between gap-6 py-4 pr-2 pl-5">
      <div className="flex min-w-0 flex-col gap-0.5">
        <p className="font-medium">{version ? `Muon ${version}` : "Muon"}</p>
        <p className="text-sm">{statusLine(state)}</p>
        {error && <p className="selectable text-sm break-words text-muted-foreground">{error}</p>}
        {warning && <p className="text-sm text-muted-foreground">{warning}</p>}
        <p className="text-sm text-muted-foreground">
          {state.lastChecked !== null && (
            <>
              Last checked <RelativeTime at={state.lastChecked} />.{" "}
            </>
          )}
          {!AUTOMATIC_CHECKS && "Development builds don't check automatically."}
        </p>
      </div>
      {ready ? (
        <Button size="sm" onClick={() => void restartToUpdate()}>
          {warning ? "Restart anyway" : "Restart to update"}
        </Button>
      ) : (
        <Button variant="outline" size="sm" disabled={!canCheck(state)} onClick={() => void checkForUpdates()}>
          Check now
        </Button>
      )}
    </div>
  );
}
