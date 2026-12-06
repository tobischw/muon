import { useEffect, useState } from "react";
import { api } from "@/lib/api";
import { openExternal } from "@/lib/os";
import type { Reachability } from "@/lib/protocol";
import { FIX_LABEL, reachableThrough, reachVerdict, TAILSCALE_DOWNLOAD } from "./reach";

/**
 * Before a project's first share: who could reach this Mac, with its relays tried for real, in a
 * line with one way to fix it (ux §3). Information only; sharing never waits for it.
 */
export function ReachCheck({ onSetUpRelay }: { onSetUpRelay: () => void }) {
  const [check, setCheck] = useState<Reachability | null>(null);
  const [checking, setChecking] = useState(true);

  useEffect(() => {
    let current = true;
    // A failed check says nothing; the dialog works the same without it.
    api
      .checkReachability()
      .then((found) => current && setCheck(found))
      .catch(() => {})
      .finally(() => current && setChecking(false));
    return () => {
      current = false;
    };
  }, []);

  const verdict = check && reachVerdict(check);
  if (!checking && !verdict) return null;
  return (
    <p className="text-sm text-muted-foreground">
      {verdict ? (
        <>
          {verdict.line}{" "}
          {verdict.fix && (
            <button
              type="button"
              className="underline underline-offset-2 hover:text-foreground"
              onClick={verdict.fix === "relay" ? onSetUpRelay : () => openExternal(TAILSCALE_DOWNLOAD)}
            >
              {FIX_LABEL[verdict.fix]}
            </button>
          )}
        </>
      ) : (
        "Checking who can reach this Mac…"
      )}
    </p>
  );
}

/** Once shared: how invites reach this Mac, as the addresses they carry say (ux §3). */
export function ReachableThroughRow({ addresses, onSetUpRelay }: { addresses: string[] | null; onSetUpRelay: () => void }) {
  const through = addresses && reachableThrough(addresses);
  return (
    <>
      <span className="text-muted-foreground">Reachable through</span>
      {through ? (
        <span className="selectable min-w-0 truncate">{through}</span>
      ) : (
        <span className="text-muted-foreground">
          {addresses && (
            <>
              Not reachable from other networks yet.{" "}
              <button type="button" className="underline underline-offset-2 hover:text-foreground" onClick={onSetUpRelay}>
                Set up
              </button>
            </>
          )}
        </span>
      )}
    </>
  );
}
