// Star ratings: the compact "★ 4.6 (128)" lists show, and the "Your rating" control's logic.
// Sources without ratings show nothing, never empty stars.
import type { ExtensionSummary, MarketplaceDetail, MarketplaceRating } from "@/lib/protocol";
import { formatCount } from "./model";

export const STAR_COUNT = 5;

/** "★ 4.6 (128)", or null for a source without a rating. */
export function ratingLabel(rating: MarketplaceRating | null): string | null {
  if (!rating || rating.count <= 0) return null;
  return `★ ${rating.average.toFixed(1)} (${formatCount(rating.count)})`;
}

/** What a screen reader hears for the label: "Rated 4.6 out of 5 by 128 people in Muon Marketplace". */
export function ratingDescription(rating: MarketplaceRating, sourceName: string): string {
  const people = rating.count === 1 ? "1 person" : `${rating.count.toLocaleString("en-US")} people`;
  return `Rated ${rating.average.toFixed(1)} out of 5 by ${people} in ${sourceName}`;
}

/** The rating control's tooltip: what rating sends, and where. */
export function ratingPrivacyNote(sourceName: string): string {
  return `Your rating is sent to ${sourceName} with a random id used only there`;
}

/**
 * Whether the detail page offers "Your rating": the shown source takes ratings, and the extension
 * is installed from it or this install rated it there before (the engine checks the same).
 */
export function canRate(detail: Pick<MarketplaceDetail, "source" | "acceptsRatings"> | null, installed: Pick<ExtensionSummary, "source"> | null, mine: number | null): boolean {
  if (!detail?.acceptsRatings) return false;
  const fromSource = installed?.source.kind === "marketplace" && installed.source.sourceId === detail.source;
  return fromSource || mine !== null;
}

/** How many stars to fill: the one hovered previews, else the saved rating, else none. */
export function filledStars(hovered: number | null, saved: number | null): number {
  return hovered ?? saved ?? 0;
}

/** "Rate 3 stars", "Rate 1 star". */
export function starLabel(stars: number): string {
  return `Rate ${stars} ${stars === 1 ? "star" : "stars"}`;
}

/** Arrow keys move the rating by one, Home and End jump to the ends; null for other keys. */
export function starsForKey(key: string, current: number | null): number | null {
  const at = current ?? 0;
  switch (key) {
    case "ArrowRight":
    case "ArrowUp":
      return Math.min(STAR_COUNT, at + 1);
    case "ArrowLeft":
    case "ArrowDown":
      return Math.max(1, at - 1);
    case "Home":
      return 1;
    case "End":
      return STAR_COUNT;
    default:
      return null;
  }
}
