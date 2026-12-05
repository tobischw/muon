import { useEffect, useRef, useState } from "react";
import { api } from "@/lib/api";
import type { MarketplaceSourceSummary } from "@/lib/protocol";
import { emptyList, failed, listKeys, loadMore, received, retry, sync, type MarketplaceFilter, type MarketplaceList, type Step } from "./marketplace-list";
import { errorMessage } from "./store";

export interface MarketplaceListHandle {
  list: MarketplaceList;
  loadMore: () => void;
  retry: () => void;
}

/** Runs the paging steps from `marketplace-list.ts`: sends their requests and folds the answers back in. */
export function useMarketplaceList(filter: MarketplaceFilter, sources: readonly MarketplaceSourceSummary[], generation: number): MarketplaceListHandle {
  const [list, setList] = useState(emptyList);
  // The latest state, for answers that arrive between renders.
  const current = useRef(list);

  // Created once, so `loadMore` and `retry` keep their identity across renders.
  const [handle] = useState(() => {
    const apply = (step: Step) => {
      current.current = step.state;
      setList(step.state);
      const { request } = step;
      if (!request) return;
      api.marketplaceSearch(request.query).then(
        (results) => apply(received(current.current, request.ticket, results)),
        (err: unknown) => apply(failed(current.current, request.ticket, errorMessage(err))),
      );
    };
    return {
      apply,
      loadMore: () => apply(loadMore(current.current)),
      retry: () => apply(retry(current.current)),
    };
  });

  const keys = listKeys(filter, sources, generation);
  useEffect(() => {
    handle.apply(sync(current.current, filter, keys));
    // The keys capture everything in `filter` and `sources` that matters.
  }, [keys.filter, keys.refresh]);

  return { list, loadMore: handle.loadMore, retry: handle.retry };
}
