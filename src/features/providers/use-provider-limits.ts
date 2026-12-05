import { useEffect, useState } from "react";
import { api, onEngineEvent } from "@/lib/api";
import type { ProviderLimits } from "@/lib/protocol";

/**
 * What each provider last said about rate limits and credit, by provider id. Fetching also asks
 * the providers for fresh credit, which arrives as `providerLimitsChanged` while this is mounted.
 */
export function useProviderLimits(): Record<string, ProviderLimits> {
  const [byProvider, setByProvider] = useState<Record<string, ProviderLimits>>({});

  useEffect(() => {
    let active = true;
    const merge = (limits: ProviderLimits) => setByProvider((all) => ({ ...all, [limits.providerId]: limits }));
    const unlisten = onEngineEvent((event) => {
      if (event.type === "providerLimitsChanged") merge(event.limits);
    });
    api.providerLimits().then(
      (all) => {
        // Events that arrived meanwhile are newer than this snapshot.
        const snapshot = Object.fromEntries(all.map((limits) => [limits.providerId, limits]));
        if (active) setByProvider((current) => ({ ...snapshot, ...current }));
      },
      // Limits are extra information; Settings works without them.
      () => {},
    );
    return () => {
      active = false;
      void unlisten.then((stop) => stop());
    };
  }, []);

  return byProvider;
}
