// Pure helpers for the Extensions view: risk groups, update diffs, list filtering, labels.
// No React, no I/O.
import type {
  Capability,
  CapabilityGroup,
  ExtensionSource,
  ExtensionSummary,
  InstallPhase,
  MarketplaceDetail,
  MarketplaceEntry,
  MarketplaceSourceSummary,
} from "@/lib/protocol";
import { fileName } from "@/lib/path";
import { contributesKind } from "./contributes";

// ---- Capabilities -------------------------------------------------------------------------------

/** Highest risk first: the order the consent dialog and detail page list them in. */
export const CAPABILITY_GROUPS: readonly CapabilityGroup[] = ["agents", "code", "data", "muon", "low"];

export const CAPABILITY_GROUP_TITLE: Record<CapabilityGroup, string> = {
  agents: "Can change what agents do",
  code: "Can run code on your computer",
  data: "Can read or send your data",
  muon: "Can change Muon",
  low: "Low risk",
};

/** The same, as a phrase after "This extension can …". */
const CAPABILITY_GROUP_PHRASE: Record<Exclude<CapabilityGroup, "low">, string> = {
  agents: "change what agents do",
  code: "run code on your computer",
  data: "read or send your data",
  muon: "change Muon",
};

export function isHighRisk(group: CapabilityGroup): group is Exclude<CapabilityGroup, "low"> {
  return group !== "low";
}

export interface CapabilityItem {
  capability: Capability;
  /** Not granted to the installed version: an update adds or changes it. */
  isNew: boolean;
}

/** `mcp:fetch#1a2b…` → `mcp:fetch`: a capability id without the hash of its details. */
export function baseId(id: string): string {
  return id.split("#")[0];
}

/** The label an update's capability gets: "Changed" when the installed version has it with other details. */
export function capabilityMark(item: CapabilityItem): "New" | "Changed" | null {
  if (!item.isNew) return null;
  return item.capability.previousDetail != null ? "Changed" : "New";
}

export interface CapabilitySection {
  group: CapabilityGroup;
  title: string;
  items: CapabilityItem[];
}

/**
 * Capabilities grouped by risk, highest first, empty groups left out. Ids in `newIds` are marked
 * new and lead their group, so an update's additions are the first thing read. An id without its
 * detail hash (`mcp:fetch`, as a marketplace index lists it) marks that capability whatever its hash.
 */
export function groupCapabilities(capabilities: readonly Capability[], newIds: readonly string[] = []): CapabilitySection[] {
  const fresh = new Set(newIds);
  return CAPABILITY_GROUPS.flatMap((group) => {
    const items = capabilities
      .filter((capability) => capability.group === group)
      .map((capability) => ({ capability, isNew: fresh.has(capability.id) || fresh.has(baseId(capability.id)) }))
      .sort((a, b) => Number(b.isNew) - Number(a.isNew));
    return items.length > 0 ? [{ group, title: CAPABILITY_GROUP_TITLE[group], items }] : [];
  });
}

/** "run code on your computer and read or send your data", or null when nothing is high risk. */
export function riskSummary(capabilities: readonly Capability[]): string | null {
  const phrases = CAPABILITY_GROUPS.filter(isHighRisk)
    .filter((group) => capabilities.some((c) => c.group === group))
    .map((group) => CAPABILITY_GROUP_PHRASE[group]);
  return phrases.length > 0 ? joinWithAnd(phrases) : null;
}

/** "Can run code on your computer · Can read or send your data", or "Low risk": a "What it can do" line. */
export function capabilityHeadline(capabilities: readonly Capability[]): string {
  const risky = CAPABILITY_GROUPS.filter(isHighRisk).filter((group) => capabilities.some((c) => c.group === group));
  return risky.length > 0 ? risky.map((group) => CAPABILITY_GROUP_TITLE[group]).join(" · ") : CAPABILITY_GROUP_TITLE.low;
}

/** The trust notice for high-risk capabilities, or null when there are none. */
export function trustNotice(capabilities: readonly Capability[], publisher: string): string | null {
  const summary = riskSummary(capabilities);
  return summary ? `This extension can ${summary}. Install it only if you trust ${publisher}.` : null;
}

function joinWithAnd(items: readonly string[]): string {
  if (items.length <= 1) return items.join("");
  return `${items.slice(0, -1).join(", ")} and ${items.at(-1)}`;
}

/** What an update asks about again, e.g. "1 new capability and 2 changed capabilities", or null for nothing. */
export function updateChanges(capabilities: readonly Capability[], newIds: readonly string[]): string | null {
  const fresh = new Set(newIds);
  const asked = capabilities.filter((c) => fresh.has(c.id));
  const changed = asked.filter((c) => c.previousDetail != null).length;
  const added = asked.length - changed;
  const parts = [
    added > 0 ? plural(added, "new capability", "new capabilities") : null,
    changed > 0 ? plural(changed, "changed capability", "changed capabilities") : null,
  ].filter((part) => part !== null);
  return parts.length > 0 ? parts.join(" and ") : null;
}

/**
 * Whether installing needs the user's consent. A fresh install always asks; an update asks only
 * when it adds a capability or changes one (another command, matcher or host).
 */
export function needsConsent(plan: { replaces: string | null; newPermissions: readonly string[] }): boolean {
  return plan.replaces === null || plan.newPermissions.length > 0;
}

/** A linked dev folder whose reload added capabilities the user hasn't approved. */
export type DevAwaitingConsent = ExtensionSummary & { source: { kind: "dev"; path: string } };

/**
 * Dev extensions to ask about again: ones with unapproved capabilities, each set of them asked once
 * (`asked` holds the keys of sets already asked, answered or not).
 */
export function devLinksAwaitingConsent(extensions: readonly ExtensionSummary[], asked: ReadonlySet<string>): DevAwaitingConsent[] {
  return extensions.filter(
    (e): e is DevAwaitingConsent => e.source.kind === "dev" && e.pendingPermissions.length > 0 && !asked.has(devConsentKey(e)),
  );
}

export function devConsentKey(extension: Pick<ExtensionSummary, "id" | "pendingPermissions">): string {
  return `${extension.id}:${[...extension.pendingPermissions].sort().join(",")}`;
}

/** Publisher from an extension id ("acme.web-kit" → "acme"), when nothing better is known. */
export function publisherOf(id: string): string {
  return id.split(".")[0] ?? id;
}

// ---- Installed extensions -----------------------------------------------------------------------

export function isBundled(extension: Pick<ExtensionSummary, "source">): boolean {
  return extension.source.kind === "bundled";
}

/** Enabled where it's asked about: the project's override, else the global flag. */
export function isEnabled(extension: Pick<ExtensionSummary, "enabledGlobally" | "projectOverride">): boolean {
  return extension.projectOverride ? extension.projectOverride === "enabled" : extension.enabledGlobally;
}

export function problemCount(extension: Pick<ExtensionSummary, "problems" | "runtimeProblems">): number {
  return extension.problems.length + extension.runtimeProblems.length;
}

export type ExtensionState = "enabled" | "disabled" | "problems" | "update";

/** The glyph at the end of a list row; problems outrank an update, which outranks enablement. */
export function extensionState(extension: ExtensionSummary): ExtensionState {
  if (problemCount(extension) > 0 || extension.status === "error" || extension.status === "incompatible") return "problems";
  if (extension.update) return "update";
  return isEnabled(extension) && extension.status === "active" ? "enabled" : "disabled";
}

export const STATE_GLYPH: Record<ExtensionState, string> = { enabled: "●", disabled: "○", problems: "!", update: "↑" };
export const STATE_LABEL: Record<ExtensionState, string> = {
  enabled: "Enabled",
  disabled: "Disabled",
  problems: "Has problems",
  update: "Update available",
};

/** Every word of the query appears in one of the fields (case-insensitive). */
export function matchesQuery(fields: readonly string[], query: string): boolean {
  const haystack = fields.join(" ").toLowerCase();
  return query.toLowerCase().split(/\s+/).filter(Boolean).every((word) => haystack.includes(word));
}

/** Installed extensions matching the query, category and contribution kind, bundled ones last, by name. */
export function filterInstalled(extensions: readonly ExtensionSummary[], query: string, category: string | null = null, contributes: string | null = null): ExtensionSummary[] {
  return extensions
    .filter((e) => category === null || e.categories.includes(category))
    .filter((e) => contributesKind(e.contributes, contributes))
    .filter((e) => matchesQuery([e.displayName, e.id, e.description, ...e.categories], query))
    .sort((a, b) => Number(isBundled(a)) - Number(isBundled(b)) || a.displayName.localeCompare(b.displayName));
}

/** Extensions with an update, optionally only those adding one contribution kind. */
export function withUpdates(extensions: readonly ExtensionSummary[], contributes: string | null = null): ExtensionSummary[] {
  return extensions.filter((e) => e.update !== null && contributesKind(e.contributes, contributes));
}

// ---- Marketplace --------------------------------------------------------------------------------

/** The manifest's category enum (docs/schemas/muon-extension.schema.json). */
export const CATEGORIES = ["themes", "skills", "writing", "providers", "tools", "commands", "previews", "permissions", "panels", "hooks", "other"] as const;

export function categoryLabel(category: string): string {
  return category.charAt(0).toUpperCase() + category.slice(1);
}

/**
 * The source shown under an entry, or null for the default source. The first configured source is
 * the default: Muon ships with one, and added sources go after it.
 */
export function sourceLabel(sourceId: string, sources: readonly MarketplaceSourceSummary[]): string | null {
  if (sources.length === 0 || sources[0].id === sourceId) return null;
  return sources.find((s) => s.id === sourceId)?.name ?? sourceId;
}

export interface MarketplaceSections {
  recommended: MarketplaceEntry[];
  featured: MarketplaceEntry[];
  rest: MarketplaceEntry[];
}

/**
 * Splits results for display. Without a query, the project's recommendations come first, then
 * featured entries; while searching, results keep the engine's relevance order.
 */
export function marketplaceSections(entries: readonly MarketplaceEntry[], recommended: readonly string[], searching: boolean): MarketplaceSections {
  if (searching) return { recommended: [], featured: [], rest: [...entries] };
  const wanted = new Set(recommended);
  const isRecommended = (e: MarketplaceEntry) => wanted.has(e.id) && e.installed === null;
  return {
    recommended: entries.filter(isRecommended),
    featured: entries.filter((e) => !isRecommended(e) && e.featured),
    rest: entries.filter((e) => !isRecommended(e) && !e.featured),
  };
}

type ListedVersion = MarketplaceDetail["versions"][number];

/** Versions offered besides `current`: ones this Muon can run that weren't withdrawn. */
export function otherInstallableVersions(versions: readonly ListedVersion[], current: string): string[] {
  return versions.filter((v) => v.compatible && !v.yanked && v.version !== current).map((v) => v.version);
}

/** The muted note after a version in the Versions table. */
export function versionNote(version: ListedVersion, installed: string | null): string {
  const notes = [
    version.version === installed && "Installed",
    version.yanked && "Yanked",
    !version.yanked && !version.compatible && `Needs Muon ${version.engines}`,
  ];
  return notes.filter(Boolean).join(" · ");
}

/** Why a source URL can't be added, or null. https only, except localhost for development. */
export function sourceUrlProblem(url: string): string | null {
  let parsed: URL;
  try {
    parsed = new URL(url.trim());
  } catch {
    return "Enter a full URL, like https://example.com/marketplace";
  }
  const local = ["localhost", "127.0.0.1", "[::1]"].includes(parsed.hostname);
  if (parsed.protocol === "https:" || (local && parsed.protocol === "http:")) return null;
  return "Sources must use https";
}

// ---- Labels -------------------------------------------------------------------------------------

/** Where an installed extension came from, in a few words. */
export function sourceDescription(source: ExtensionSource, sources: readonly MarketplaceSourceSummary[]): string {
  switch (source.kind) {
    case "bundled":
      return "Built-in";
    case "marketplace":
      return sources.find((s) => s.id === source.sourceId)?.name ?? source.url;
    case "file":
      return `From ${fileName(source.path)}`;
    case "folder":
      return `From ${source.path}`;
    case "dev":
      return "Development";
    case "managed":
      return "Added in Muon";
  }
}

/** "Downloading 42%", "Verifying", … for the install progress bar. */
export function installLabel(phase: InstallPhase, received: number, total: number): string {
  switch (phase) {
    case "downloading":
      return total > 0 ? `Downloading ${Math.min(100, Math.round((received / total) * 100))}%` : "Downloading";
    case "verifying":
      return "Verifying";
    case "installing":
      return "Installing";
    case "done":
      return "Installed";
    case "failed":
      return "Failed";
  }
}

/** 0 to 1, for the bar: downloading fills most of it, the quick steps the rest. */
export function installFraction(phase: InstallPhase, received: number, total: number): number {
  switch (phase) {
    case "downloading":
      return total > 0 ? 0.8 * Math.min(1, received / total) : 0.1;
    case "verifying":
      return 0.85;
    case "installing":
      return 0.95;
    case "done":
    case "failed":
      return 1;
  }
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function formatCount(n: number): string {
  if (n < 1000) return String(n);
  if (n < 1_000_000) return `${(n / 1000).toFixed(n < 10_000 ? 1 : 0).replace(/\.0$/, "")}k`;
  return `${(n / 1_000_000).toFixed(1).replace(/\.0$/, "")}M`;
}

export function plural(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}
