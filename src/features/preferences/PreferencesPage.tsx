import { lazy, Suspense, useEffect, useId, useMemo, useState, type ReactNode } from "react";
import { FileJson, SlidersHorizontal, TriangleAlert } from "lucide-react";
import { matchesQuery } from "@/components/search/search";
import { Button } from "@/components/ui/button";
import { ExtensionSettingsSummary } from "@/features/extensions/ExtensionSettingsSummary";
import { ExternalAgentsSection } from "@/features/external/ExternalAgentsSection";
import { EXTERNAL_AGENTS, EXTERNAL_AGENTS_TERMS } from "@/features/external/settings";
import { ProfilePicture } from "@/features/multiplayer/ProfilePicture";
import { SignedInRows } from "@/features/multiplayer/TeamSignIn";
import { McpServersSection } from "@/features/project/McpServersSection";
import { MCP_SERVERS, MCP_SERVERS_TERMS } from "@/features/project/settings";
import { PROVIDERS, PROVIDERS_TERMS, ProvidersSection } from "@/features/providers";
import { RunnersSection } from "@/features/runners/RunnersSection";
import { RUNNERS, RUNNERS_TERMS } from "@/features/runners/settings";
import { ThemeButton } from "@/features/themes/ThemeButton";
import { UPDATES_SECTION } from "@/features/updates/model";
import { UpdatesStatus } from "@/features/updates/UpdatesStatus";
import type { JsonValue, Preferences, SettingSpec } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { CategoryNav, type NavCategory } from "./CategoryNav";
import { CopyButton } from "@/components/CopyButton";
import { useSettingsSection } from "./host";
import { filterSpecs, groupByCategory, groupExtension, sectionEntries, type NavSection, type SettingGroup } from "./model";
import { SettingRow } from "./SettingRow";
import { usePreferences } from "./store";

const SettingsJsonEditor = lazy(() => import("./SettingsJsonEditor"));

const NO_SPECS: SettingSpec[] = [];
const NO_LOCKED: string[] = [];
/** Sections with views of their own rather than settings.json keys, listed first. */
const VIEW_SECTIONS = [
  { name: PROVIDERS, terms: PROVIDERS_TERMS, View: ProvidersSection },
  { name: EXTERNAL_AGENTS, terms: EXTERNAL_AGENTS_TERMS, View: ExternalAgentsSection },
  { name: MCP_SERVERS, terms: MCP_SERVERS_TERMS, View: McpServersSection },
  { name: RUNNERS, terms: RUNNERS_TERMS, View: RunnersSection },
];
/** Categories listed as settings rows: a view section shows its own category's settings itself (e.g. `externalAgents.disabled` as switches). */
const listedAsSettings = (group: SettingGroup) => !VIEW_SECTIONS.some((v) => v.name === group.category);
/** The first page: default model, effort and mode, smart models and how agents work. */
const AGENTS_AND_MODELS = "Agents + Models";
/** The nav heading over the categories extensions contribute, one per extension. */
const EXTENSIONS_SECTION = "Extensions";
/** Ends with a button into the quick theme picker. */
const APPEARANCE = "Appearance";
/** Shared projects' settings, with the team servers this Mac is signed in to above them. */
const MULTIPLAYER = "Multiplayer";
/** The headings of the category nav and the order under each. Extensions add their categories at the end. */
const NAV_SECTIONS: NavSection[] = [
  { title: "Agents", categories: [AGENTS_AND_MODELS, PROVIDERS, EXTERNAL_AGENTS, "Instructions", "Context", "Writing", "Permissions", "Tools"] },
  { title: "Connections", categories: [MCP_SERVERS, RUNNERS] },
  { title: "Workspace", categories: ["Threads", "Projects", "Browser"] },
  { title: "Interface", categories: [APPEARANCE, "Editor", "Notifications"] },
  { title: "Muon", categories: [UPDATES_SECTION] },
  { title: EXTENSIONS_SECTION, categories: ["Marketplace"] },
];

type Mode = "ui" | "json";

/** Settings like VS Code's: categories, search, real controls, or the raw settings.json. Fills its container. */
export function PreferencesPage() {
  const prefs = usePreferences((s) => s.prefs);
  const [mode, setMode] = useState<Mode>("ui");
  // Once opened, the JSON editor stays mounted (hidden) so switching back to the UI keeps unsaved edits.
  const [jsonOpened, setJsonOpened] = useState(false);

  useEffect(() => {
    void usePreferences.getState().load();
  }, []);

  const showJson = () => {
    setJsonOpened(true);
    setMode("json");
  };

  return (
    <div className="flex h-full min-h-0 flex-col bg-background">
      <Toolbar prefs={prefs} mode={mode} onShowJson={showJson} onShowUi={() => setMode("ui")} />
      <div className="relative min-h-0 flex-1">
        {jsonOpened && prefs && (
          <div className={cn("absolute inset-0", mode !== "json" && "hidden")}>
            <Suspense fallback={null}>
              <SettingsJsonEditor prefs={prefs} />
            </Suspense>
          </div>
        )}
        {mode === "ui" && <SettingsUi prefs={prefs} onEditJson={showJson} />}
      </div>
    </div>
  );
}

interface ToolbarProps {
  prefs: Preferences | null;
  mode: Mode;
  onShowJson: () => void;
  onShowUi: () => void;
}

function Toolbar({ prefs, mode, onShowJson, onShowUi }: ToolbarProps) {
  const problems = prefs?.problems.length ?? 0;
  return (
    <div className="flex h-12 shrink-0 items-center gap-2 border-b px-4">
      {prefs && (
        <>
          <code className="selectable min-w-0 truncate font-mono text-xs text-muted-foreground" title={prefs.path}>
            {prefs.path}
          </code>
          <CopyButton text={prefs.path} label="Copy path" />
        </>
      )}
      <div className="flex-1" />
      {mode === "ui" && problems > 0 && (
        <Button variant="ghost" size="sm" onClick={onShowJson} className="text-muted-foreground">
          <TriangleAlert className="text-status-waiting" />
          {problems === 1 ? "1 problem" : `${problems} problems`}
        </Button>
      )}
      {mode === "ui" ? (
        <Button variant="outline" size="sm" onClick={onShowJson} disabled={!prefs}>
          <FileJson />
          Edit settings.json
        </Button>
      ) : (
        <Button variant="outline" size="sm" onClick={onShowUi}>
          <SlidersHorizontal />
          UI
        </Button>
      )}
    </div>
  );
}

function SettingsUi({ prefs, onEditJson }: { prefs: Preferences | null; onEditJson: () => void }) {
  const error = usePreferences((s) => s.error);
  const [query, setQuery] = useState("");
  const selected = useSettingsSection((s) => s.section);
  const sectionPrefix = useId();
  const sectionId = (category: string) => `${sectionPrefix}-${category}`;

  const specs = prefs?.specs ?? NO_SPECS;
  const groups = useMemo(() => groupByCategory(specs).filter(listedAsSettings), [specs]);
  const matches = useMemo(() => groupByCategory(filterSpecs(specs, query)).filter(listedAsSettings), [specs, query]);
  const searching = query.trim() !== "";
  const viewMatches = searching ? VIEW_SECTIONS.filter((v) => matchesQuery(v.terms, query)) : [];
  const count = searching ? viewMatches.length + matches.reduce((n, group) => n + group.specs.length, 0) : null;

  const categories: NavCategory[] = sectionEntries(
    [
      ...VIEW_SECTIONS.map((v) => ({ name: v.name, extension: false, count: null })),
      ...groups.map((g) => ({
        name: g.category,
        extension: groupExtension(g) !== null,
        extensionId: groupExtension(g),
        count: searching ? (matches.find((m) => m.category === g.category)?.specs.length ?? 0) : g.specs.length,
      })),
    ],
    NAV_SECTIONS,
    EXTENSIONS_SECTION,
  );
  const settingsFirst = categories.find((c) => c.count !== null)?.name ?? null;
  const current = categories.some((c) => c.name === selected) ? selected : settingsFirst;
  // Without settings only Providers works: show it once loading has failed (not while loading, to avoid a flash).
  const view = VIEW_SECTIONS.find((v) => v.name === (current === null && error !== null ? PROVIDERS : current));

  const select = (category: string) => {
    const section = searching ? document.getElementById(sectionId(category)) : null;
    if (section) return section.scrollIntoView({ block: "start", behavior: "smooth" });
    setQuery("");
    useSettingsSection.setState({ section: category });
  };

  return (
    <div className="flex h-full">
      <CategoryNav categories={categories} selected={current ?? AGENTS_AND_MODELS} onSelect={select} query={query} onQuery={setQuery} matchCount={count} />
      <main className="min-w-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex max-w-3xl flex-col gap-8 px-6 py-6">
          {!prefs && <LoadState />}
          {searching ? (
            <SearchResults query={query} views={viewMatches} matches={matches} order={categories.map((c) => c.name)} values={prefs?.values ?? {}} sectionId={sectionId} onEditJson={onEditJson} />
          ) : view ? (
            <Section id={sectionId(view.name)} title={view.name}>
              <view.View />
            </Section>
          ) : (
            prefs && (
              <CategorySection group={groups.find((g) => g.category === current)} values={prefs.values} sectionId={sectionId} onEditJson={onEditJson} />
            )
          )}
        </div>
      </main>
    </div>
  );
}

interface SectionsProps {
  values: Record<string, JsonValue>;
  sectionId: (category: string) => string;
  onEditJson: () => void;
  /** While searching, to mark where setting titles match. */
  query?: string;
}

interface SearchResultsProps extends SectionsProps {
  /** The view sections the query matches. */
  views: typeof VIEW_SECTIONS;
  matches: SettingGroup[];
  /** Category names in nav order, so results read in the same order as the nav. */
  order: string[];
}

/** Every match, by category. When nothing matches, the search field says so. */
function SearchResults({ views, matches, order, ...sections }: SearchResultsProps) {
  const results = [
    ...views.map((view) => ({ name: view.name, view })),
    ...matches.map((group) => ({ name: group.category, group })),
  ].sort((a, b) => order.indexOf(a.name) - order.indexOf(b.name));
  return results.map((result) =>
    "view" in result ? (
      <Section key={result.name} id={sections.sectionId(result.name)} title={result.name}>
        <result.view.View />
      </Section>
    ) : (
      <CategorySection key={result.name} group={result.group} {...sections} />
    ),
  );
}

function CategorySection({ group, values, sectionId, onEditJson, query }: { group: SettingGroup | undefined } & SectionsProps) {
  const set = usePreferences((s) => s.set);
  const locked = usePreferences((s) => s.prefs?.locked ?? NO_LOCKED);
  if (!group) return null;
  const extensionId = groupExtension(group);
  return (
    <Section id={sectionId(group.category)} title={group.category}>
      {extensionId && <ExtensionSettingsSummary extensionId={extensionId} />}
      {group.category === UPDATES_SECTION && <UpdatesStatus />}
      {group.category === MULTIPLAYER && <SignedInRows />}
      {group.category === MULTIPLAYER && <ProfilePicture />}
      {group.specs.map((spec) => (
        <SettingRow
          key={spec.key}
          spec={spec}
          value={values[spec.key]}
          onChange={(value) => void set(spec.key, value)}
          onEditJson={onEditJson}
          query={query}
          locked={locked.includes(spec.key)}
        />
      ))}
      {group.category === APPEARANCE && (
        <div className="py-4 pl-5">
          <ThemeButton />
        </div>
      )}
    </Section>
  );
}

function Section({ id, title, children }: { id: string; title: string; children: ReactNode }) {
  const titleId = `${id}-title`;
  return (
    <section id={id} aria-labelledby={titleId} className="flex scroll-mt-6 flex-col">
      <h2 id={titleId} className="pb-1 pl-5 text-lg font-semibold tracking-tight">
        {title}
      </h2>
      {children}
    </section>
  );
}

/** Shown until settings load: nothing while loading, a calm note with a retry if the engine can't provide them. */
function LoadState() {
  const error = usePreferences((s) => s.error);
  const loading = usePreferences((s) => s.loading);
  const reload = usePreferences((s) => s.reload);
  if (!error) return null;
  return (
    <div role="status" className="ml-5 flex items-start justify-between gap-4 rounded-lg border px-4 py-3">
      <div className="min-w-0">
        <p className="text-sm font-medium">Settings aren’t available right now</p>
        <p className="selectable mt-0.5 text-xs break-words text-muted-foreground">{error}</p>
      </div>
      <Button variant="outline" size="sm" onClick={() => void reload()} disabled={loading}>
        Retry
      </Button>
    </div>
  );
}
