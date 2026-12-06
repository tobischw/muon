// What the Extensions tab shows: which list, the search and filters, and the selected extension.
// Lives outside the page so ⌘K, Settings and the providers list can open it at something.
import { create } from "zustand";
import { useTabs } from "@/features/workspace/tabs-store";
import type { MarketplaceSort } from "@/lib/protocol";
import type { ContributionKind } from "./contributes";

export type ExtensionsList = "installed" | "marketplace" | "updates";

export interface ExtensionSelection {
  id: string;
  /** The marketplace source to show (and install) it from; null for the installed copy's own. */
  source: string | null;
}

interface ExtensionsViewStore {
  list: ExtensionsList;
  query: string;
  category: string | null;
  /** Contribution kind filter (a manifest `contributes` key); null for any. Kept across the three lists. */
  contributes: string | null;
  /** Marketplace source filter; null for all enabled sources. */
  source: string | null;
  /** The Marketplace list's order. */
  sort: MarketplaceSort;
  selected: ExtensionSelection | null;
  /** Bumped to move focus to the search field. */
  searchRequest: number;
  /** How many Marketplace results the shown search found; null while browsing or loading. */
  marketplaceMatches: number | null;
  sourcesOpen: boolean;
}

export const useExtensionsView = create<ExtensionsViewStore>(() => ({
  list: "installed",
  query: "",
  category: null,
  contributes: null,
  source: null,
  sort: "relevance",
  selected: null,
  searchRequest: 0,
  marketplaceMatches: null,
  sourcesOpen: false,
}));

export function showList(list: ExtensionsList): void {
  useExtensionsView.setState({ list, category: null });
}

export function selectExtension(selected: ExtensionSelection | null): void {
  useExtensionsView.setState({ selected });
}

/** Opens the Extensions tab, optionally at a list, a category or an extension, or with the search focused. */
export function openExtensions(options: { list?: ExtensionsList; category?: string; select?: ExtensionSelection; focusSearch?: boolean } = {}): void {
  useExtensionsView.setState((s) => ({
    list: options.list ?? s.list,
    category: options.category ?? s.category,
    selected: options.select ?? s.selected,
    searchRequest: options.focusSearch ? s.searchRequest + 1 : s.searchRequest,
  }));
  useTabs.getState().openExtensions();
}

/** Opens the Marketplace listing only extensions that add `kind`, with no other filter in the way. */
export function browseContributions(kind: ContributionKind): void {
  useExtensionsView.setState({ query: "", category: null, source: null, contributes: kind });
  openExtensions({ list: "marketplace" });
}

/** Opens the Extensions tab at an installed extension's page. */
export function showExtension(id: string): void {
  openExtensions({ list: "installed", select: { id, source: null } });
}

export function openManageSources(): void {
  openExtensions({ list: "marketplace" });
  useExtensionsView.setState({ sourcesOpen: true });
}
