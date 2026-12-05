// Everything the detail page shows for one extension: the installed copy's detail and, when it
// comes (or could come) from a marketplace, the listing with its versions.
import { useEffect, useState } from "react";
import { api } from "@/lib/api";
import type { ExtensionDetail, ExtensionSummary, MarketplaceDetail } from "@/lib/protocol";
import { errorMessage, useExtensions } from "./store";
import type { ExtensionSelection } from "./view";

export interface ExtensionDetailState {
  /** The installed summary, straight from the list (always current). */
  installed: ExtensionSummary | null;
  /** The installed copy's README, capabilities and contributions; null until loaded or if it failed. */
  detail: ExtensionDetail | null;
  market: MarketplaceDetail | null;
  loading: boolean;
  /** Why nothing could be loaded; null if either half arrived. */
  error: string | null;
}

/** The marketplace source to read the listing from: the selection's, else the installed copy's. */
function listingSource(selection: ExtensionSelection, installed: ExtensionSummary | null): string | null | undefined {
  if (selection.source) return selection.source;
  if (!installed) return null;
  // Bundled, file, folder and dev extensions have no listing to read.
  return installed.source.kind === "marketplace" ? installed.source.sourceId : undefined;
}

export function useExtensionDetail(selection: ExtensionSelection): ExtensionDetailState {
  const installed = useExtensions((s) => s.list?.extensions.find((e) => e.id === selection.id) ?? null);
  const projectId = useExtensions((s) => s.projectId);
  const generation = useExtensions((s) => s.list?.generation ?? 0);
  const isInstalled = installed !== null;
  const source = listingSource(selection, installed);

  const [state, setState] = useState<Omit<ExtensionDetailState, "installed">>({ detail: null, market: null, loading: true, error: null });

  useEffect(() => {
    let current = true;
    setState((s) => ({ ...s, loading: true }));
    Promise.allSettled([
      isInstalled ? api.extensionDetail(selection.id, projectId) : Promise.resolve(null),
      source !== undefined ? api.marketplaceDetail(selection.id, source) : Promise.resolve(null),
    ]).then(([detail, market]) => {
      if (!current) return;
      const failures = [detail, market].flatMap((r) => (r.status === "rejected" ? [errorMessage(r.reason)] : []));
      const value = <T>(r: PromiseSettledResult<T | null>) => (r.status === "fulfilled" ? r.value : null);
      const loaded = { detail: value(detail), market: value(market) };
      setState({ ...loaded, loading: false, error: !loaded.detail && !loaded.market && failures.length > 0 ? failures[0] : null });
    });
    return () => {
      current = false;
    };
  }, [selection.id, source, isInstalled, projectId, generation]);

  return { installed, ...state };
}
