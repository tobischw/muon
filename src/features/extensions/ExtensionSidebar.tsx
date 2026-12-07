import { useEffect, useLayoutEffect, useRef, type ReactNode, type RefObject } from "react";
import { ResizableSidebar, SidebarHeading } from "@/components/ResizableSidebar";
import { focusFirstRow, stepRowFocus } from "@/components/search/list-focus";
import { NO_MATCHES } from "@/components/search/search";
import { SearchField } from "@/components/search/SearchField";
import { Button } from "@/components/ui/button";
import { useDebounced } from "@/hooks/use-debounced";
import type { ExtensionSummary, MarketplaceEntry, MarketplaceSourceSummary } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { ExtensionActions } from "./ExtensionActions";
import { ExtensionRow } from "./ExtensionRow";
import { skillsLine } from "./skills";
import { setupLine } from "./runtime-setup";
import { CONTRIBUTION_KINDS, CONTRIBUTION_LABEL } from "./contributes";
import { FilterMenu } from "./FilterMenu";
import { updateAll } from "./install";
import { canLoadMore, entryKey, SORT_OPTIONS } from "./marketplace-list";
import {
  CATEGORIES,
  categoryLabel,
  extensionState,
  filterInstalled,
  isBundled,
  marketplaceSections,
  plural,
  problemCount,
  sourceLabel,
  STATE_GLYPH,
  STATE_LABEL,
  withUpdates,
} from "./model";
import { ratingDescription, ratingLabel } from "./rating";
import { useExtensions } from "./store";
import { useMarketplaceList } from "./use-marketplace-list";
import { selectExtension, showList, useExtensionsView, type ExtensionsList } from "./view";

const CATEGORY_OPTIONS = CATEGORIES.map((c) => ({ value: c, label: categoryLabel(c) }));
const CONTRIBUTION_OPTIONS = CONTRIBUTION_KINDS.map((kind) => ({ value: kind, label: CONTRIBUTION_LABEL[kind] }));
const NO_EXTENSIONS: ExtensionSummary[] = [];
const WIDTH = { min: 240, max: 520, initial: 320 };
const EXTENSION_ROW = "[data-extension-row]";

/** Back to the search field, from the first row. */
const focusSearch = () => useExtensionsView.setState((s) => ({ searchRequest: s.searchRequest + 1 }));

/** The left column: search and the page's actions, the three lists, filters, and the rows. */
export function ExtensionSidebar() {
  const list = useExtensionsView((s) => s.list);
  const scrollRoot = useRef<HTMLDivElement>(null);
  return (
    <ResizableSidebar id="extensions" label="Extensions" limits={WIDTH}>
      <div className="flex flex-col gap-2 p-3 pb-2">
        <div className="flex items-center gap-1">
          <ExtensionSearch onArrowDown={() => focusFirstRow(scrollRoot.current, EXTENSION_ROW)} />
          <ExtensionActions />
        </div>
        <ListSwitch />
        <Filters />
      </div>
      <div
        ref={scrollRoot}
        onKeyDown={(e) => stepRowFocus(e, EXTENSION_ROW, focusSearch)}
        className="min-h-0 flex-1 overflow-y-auto px-2 pb-3"
      >
        {list === "installed" && <InstalledList />}
        {list === "marketplace" && <MarketplaceList scrollRoot={scrollRoot} />}
        {list === "updates" && <UpdatesList />}
      </div>
    </ResizableSidebar>
  );
}

function ExtensionSearch({ onArrowDown }: { onArrowDown: () => void }) {
  const query = useExtensionsView((s) => s.query);
  const searchRequest = useExtensionsView((s) => s.searchRequest);
  const count = useSearchCount();
  return (
    <SearchField
      value={query}
      onChange={(next) => useExtensionsView.setState({ query: next })}
      label="Search extensions"
      placeholder="Search extensions"
      focusRequest={searchRequest}
      onArrowDown={onArrowDown}
      count={count}
      className="flex-1"
    />
  );
}

/** How many extensions the query matches in the list shown; null without a query, or where it doesn't apply. */
function useSearchCount(): number | null {
  const list = useExtensionsView((s) => s.list);
  const query = useExtensionsView((s) => s.query);
  const category = useExtensionsView((s) => s.category);
  const contributes = useExtensionsView((s) => s.contributes);
  const marketplace = useExtensionsView((s) => s.marketplaceMatches);
  const extensions = useExtensions((s) => s.list?.extensions ?? NO_EXTENSIONS);
  if (query.trim() === "") return null;
  if (list === "installed") return filterInstalled(extensions, query, category, contributes).length;
  if (list === "marketplace") return marketplace;
  // Updates aren't searched.
  return null;
}

const LIST_LABEL: Record<ExtensionsList, string> = { installed: "Installed", marketplace: "Marketplace", updates: "Updates" };

function ListSwitch() {
  const current = useExtensionsView((s) => s.list);
  const updates = useExtensions((s) => withUpdates(s.list?.extensions ?? NO_EXTENSIONS).length);
  return (
    <div role="tablist" aria-label="Lists" className="flex gap-0.5">
      {(Object.keys(LIST_LABEL) as ExtensionsList[]).map((list) => (
        <button
          key={list}
          type="button"
          role="tab"
          aria-selected={current === list}
          onClick={() => showList(list)}
          className={cn(
            "flex h-7 items-center gap-1.5 rounded-md px-2.5 text-sm text-muted-foreground hover:text-foreground",
            current === list && "bg-secondary text-foreground",
          )}
        >
          {LIST_LABEL[list]}
          {list === "updates" && updates > 0 && <span className="text-xs tabular-nums">{updates}</span>}
        </button>
      ))}
    </div>
  );
}

function Filters() {
  const list = useExtensionsView((s) => s.list);
  const category = useExtensionsView((s) => s.category);
  const contributes = useExtensionsView((s) => s.contributes);
  const source = useExtensionsView((s) => s.source);
  const sort = useExtensionsView((s) => s.sort);
  const sources = useExtensions((s) => s.sources);
  const enabledSources = sources.filter((s) => s.enabled);
  return (
    <div className="-mx-2 flex items-center">
      {list !== "updates" && (
        <FilterMenu label="Category" value={category} options={CATEGORY_OPTIONS} onChange={(next) => useExtensionsView.setState({ category: next })} />
      )}
      <FilterMenu label="Contributes" value={contributes} options={CONTRIBUTION_OPTIONS} onChange={(next) => useExtensionsView.setState({ contributes: next })} />
      {list === "marketplace" && enabledSources.length > 1 && (
        <FilterMenu
          label="Source"
          value={source}
          options={enabledSources.map((s) => ({ value: s.id, label: s.name }))}
          onChange={(next) => useExtensionsView.setState({ source: next })}
        />
      )}
      {list === "marketplace" && (
        <FilterMenu
          label="Sort"
          value={sort === "relevance" ? null : sort}
          options={SORT_OPTIONS}
          allLabel="Relevance"
          onChange={(next) => useExtensionsView.setState({ sort: SORT_OPTIONS.find((o) => o.value === next)?.value ?? "relevance" })}
        />
      )}
    </div>
  );
}

function InstalledRow({ extension }: { extension: ExtensionSummary }) {
  // Updates aren't searched, so nothing there is marked.
  const query = useExtensionsView((s) => (s.list === "updates" ? "" : s.query));
  const selected = useExtensionsView((s) => s.selected?.id === extension.id);
  const setup = useExtensions((s) => s.runtimeSetups[extension.id]);
  const problems = problemCount(extension);
  const state = extensionState(extension);
  const label = isBundled(extension) ? "Built-in" : extension.source.kind === "dev" ? "Development" : null;
  return (
    <ExtensionRow
      icon={extension.icon}
      name={extension.displayName}
      version={extension.version}
      line={setup ? setupLine(setup) : problems > 0 ? plural(problems, "problem") : extension.description}
      label={label}
      glyph={{ char: STATE_GLYPH[state], label: STATE_LABEL[state] }}
      selected={selected}
      onSelect={() => selectExtension({ id: extension.id, source: null })}
      query={query}
    />
  );
}

function InstalledList() {
  const extensions = useExtensions((s) => s.list?.extensions ?? NO_EXTENSIONS);
  const loaded = useExtensions((s) => s.list !== null);
  const error = useExtensions((s) => s.error);
  const query = useExtensionsView((s) => s.query);
  const category = useExtensionsView((s) => s.category);
  const contributes = useExtensionsView((s) => s.contributes);
  if (!loaded) return <ListNote>{error ?? null}</ListNote>;
  const shown = filterInstalled(extensions, query, category, contributes);
  // A query that matches nothing says so in the search field.
  if (shown.length === 0) return <ListNote>{extensions.length === 0 ? "No extensions installed" : query.trim() ? null : NO_MATCHES}</ListNote>;
  return (
    <ul className="flex flex-col gap-px">
      {shown.map((extension) => (
        <InstalledRow key={extension.id} extension={extension} />
      ))}
    </ul>
  );
}

function UpdatesList() {
  const extensions = useExtensions((s) => s.list?.extensions ?? NO_EXTENSIONS);
  const contributes = useExtensionsView((s) => s.contributes);
  const pending = withUpdates(extensions, contributes);
  if (pending.length === 0) return <ListNote>{withUpdates(extensions).length > 0 ? NO_MATCHES : "Everything is up to date"}</ListNote>;
  return (
    <div className="flex flex-col gap-2">
      <Button variant="outline" size="sm" onClick={() => void updateAll()} className="mx-1 self-start">
        Update all
      </Button>
      <ul className="flex flex-col gap-px">
        {pending.map((extension) => (
          <InstalledRow key={extension.id} extension={extension} />
        ))}
      </ul>
    </div>
  );
}

function MarketplaceList({ scrollRoot }: { scrollRoot: RefObject<HTMLDivElement | null> }) {
  const text = useDebounced(useExtensionsView((s) => s.query), 200).trim();
  const category = useExtensionsView((s) => s.category);
  const contributes = useExtensionsView((s) => s.contributes);
  const source = useExtensionsView((s) => s.source);
  const sort = useExtensionsView((s) => s.sort);
  const sources = useExtensions((s) => s.sources);
  const recommended = useExtensions((s) => s.list?.recommended);
  const generation = useExtensions((s) => s.list?.generation ?? 0);
  const { list, loadMore, retry } = useMarketplaceList({ text, category, contributes, source, sort }, sources, generation);

  // New content starts at the top; a refresh in place keeps the scroll position.
  useLayoutEffect(() => scrollRoot.current?.scrollTo({ top: 0 }), [list.shownKey, scrollRoot]);

  // The search field shows how many results the search found, once they're in.
  const matches = list.searching && list.pending === null && list.error === null ? list.total : null;
  useEffect(() => useExtensionsView.setState({ marketplaceMatches: matches }), [matches]);
  useEffect(() => () => useExtensionsView.setState({ marketplaceMatches: null }), []);

  const { entries, error } = list;
  if (entries.length === 0) {
    if (error) return <PageError message={error.message} onRetry={retry} />;
    if (list.shownKey === null || list.pending) return null;
    return <ListNote>{list.searching ? null : "Nothing listed yet"}</ListNote>;
  }

  const sections = marketplaceSections(entries, recommended ?? [], list.searching || list.sorted);
  return (
    <div className="flex flex-col gap-3">
      <MarketplaceSection title="Recommended for this project" entries={sections.recommended} />
      <MarketplaceSection title="Featured" entries={sections.featured} />
      <MarketplaceSection title={sections.recommended.length + sections.featured.length > 0 ? "More" : null} entries={sections.rest} />
      {list.pending?.mode === "more" && <ListNote>Loading more…</ListNote>}
      {error && <PageError message={error.message} onRetry={retry} />}
      {canLoadMore(list) && <NearEnd root={scrollRoot} onReach={loadMore} />}
    </div>
  );
}

/** Calls `onReach` when the end of the list scrolls near; mount it again to check again. */
function NearEnd({ root, onReach }: { root: RefObject<HTMLDivElement | null>; onReach: () => void }) {
  const sentinel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const target = sentinel.current;
    if (!target) return;
    const observer = new IntersectionObserver(
      (seen) => {
        if (seen.some((e) => e.isIntersecting)) onReach();
      },
      { root: root.current, rootMargin: "0px 0px 400px 0px" },
    );
    observer.observe(target);
    return () => observer.disconnect();
  }, [root, onReach]);
  return <div ref={sentinel} aria-hidden />;
}

function PageError({ message, onRetry }: { message: string; onRetry: () => void }) {
  return (
    <p className="selectable px-2.5 py-2 text-sm break-words text-muted-foreground">
      {message}{" "}
      <button type="button" onClick={onRetry} className="text-foreground underline-offset-2 hover:underline">
        Retry
      </button>
    </p>
  );
}

function MarketplaceSection({ title, entries }: { title: string | null; entries: MarketplaceEntry[] }) {
  const query = useExtensionsView((s) => s.query);
  const sources = useExtensions((s) => s.sources);
  const selected = useExtensionsView((s) => s.selected);
  if (entries.length === 0) return null;
  return (
    <section className="flex flex-col gap-px">
      {title && <SidebarHeading>{title}</SidebarHeading>}
      <ul className="flex flex-col gap-px">
        {entries.map((entry) => (
          <ExtensionRow
            key={entryKey(entry)}
            icon={entry.icon}
            name={entry.displayName}
            version={entry.latest}
            line={entry.description}
            label={sourceLabel(entry.source, sources)}
            glyph={entry.installed ? { char: STATE_GLYPH.enabled, label: `Installed ${entry.installed}` } : null}
            rating={rowRating(entry, sources)}
            selected={selected?.id === entry.id && (selected.source === null || selected.source === entry.source)}
            onSelect={() => selectExtension({ id: entry.id, source: entry.source })}
            query={query}
            skills={skillsLine(entry.skills)}
          />
        ))}
      </ul>
    </section>
  );
}

function rowRating(entry: MarketplaceEntry, sources: readonly MarketplaceSourceSummary[]): { label: string; description: string } | null {
  const label = ratingLabel(entry.rating);
  if (!label || !entry.rating) return null;
  const name = sources.find((s) => s.id === entry.source)?.name ?? entry.source;
  return { label, description: ratingDescription(entry.rating, name) };
}

function ListNote({ children }: { children: ReactNode }) {
  if (!children) return null;
  return <p className="selectable px-2.5 py-2 text-sm break-words text-muted-foreground">{children}</p>;
}
