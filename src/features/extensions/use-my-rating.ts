// The detail page's ratings: the shown source's summary, this install's own stars, and rating.
import { useEffect, useState } from "react";
import { toast } from "sonner";
import { api } from "@/lib/api";
import type { MarketplaceDetail, MarketplaceRating } from "@/lib/protocol";
import { errorMessage } from "./store";

export interface MyRating {
  /** The source's summary, updated after rating. */
  summary: MarketplaceRating | null;
  /** This install's stars; null when it hasn't rated, or while loading. */
  mine: number | null;
  saving: boolean;
  rate: (stars: number) => void;
}

/** Reads this install's rating only from a source that takes ratings; nothing is asked of others. */
export function useMyRating(market: MarketplaceDetail | null, installedVersion: string | null): MyRating {
  const id = market?.id ?? null;
  const source = market?.source ?? null;
  const accepts = market?.acceptsRatings ?? false;
  const [summary, setSummary] = useState<MarketplaceRating | null>(market?.rating ?? null);
  const [mine, setMine] = useState<number | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => setSummary(market?.rating ?? null), [market]);

  useEffect(() => {
    setMine(null);
    if (!id || !accepts) return;
    let current = true;
    api.myRating(id, source).then(
      (stars) => current && setMine(stars),
      () => {
        // Unknown is shown as not rated; rating again replaces whatever the source has.
      },
    );
    return () => {
      current = false;
    };
  }, [id, source, accepts, installedVersion]);

  const rate = (stars: number) => {
    if (!id || saving) return;
    const before = mine;
    setMine(stars);
    setSaving(true);
    api.rateExtension(id, stars, source).then(
      (updated) => {
        setSummary(updated);
        setSaving(false);
      },
      (err: unknown) => {
        setMine(before);
        setSaving(false);
        toast.error("Couldn't save your rating", { description: errorMessage(err) });
      },
    );
  };

  return { summary, mine, saving, rate };
}
