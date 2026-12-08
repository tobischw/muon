import type { JsonValue, ModelInfo, ModelProfileSummary, ProviderSummary, TierModel } from "@/lib/protocol";
import { findModel } from "./model";

export type TierName = "frontier" | "standard" | "fast";

/** The rows of the builder, hardest work first. */
export const TIER_ROWS: { tier: TierName; title: string; hint: string }[] = [
  {
    tier: "frontier",
    title: "Hard work",
    hint: "Planning, design and subtle bugs",
  },
  {
    tier: "standard",
    title: "Everyday",
    hint: "Most implementation and fixes",
  },
  {
    tier: "fast",
    title: "Quick",
    hint: "Searches, reading and mechanical edits",
  },
];

const TIER_NAMES = TIER_ROWS.map((row) => row.tier);

/** The setting that holds the user's own profiles. */
export const OWN_PROFILES_SETTING = "agent.modelProfiles";

/** The scope the engine gives the user's own profiles in their ids. */
const OWN_SCOPE = "user/";

/** A profile as the user's `agent.modelProfiles` setting stores it. */
export interface OwnProfile {
  id: string;
  title: string;
  description?: string;
  tiers: Partial<Record<TierName, string | string[]>>;
}

/** A profile while the user builds it: the model entries of each tier, best first. */
export interface ProfileDraft {
  /** The id of the profile it edits; `null` for a new one. */
  id: string | null;
  title: string;
  description?: string;
  tiers: Record<TierName, string[]>;
}

/** A model family the builder offers for a tier. */
export interface TierPick {
  entry: string;
  model: string;
  label: string;
  provider: string;
}

function usable(provider: ProviderSummary): boolean {
  return provider.keyStatus !== "missing" && provider.error === null;
}

/** The model families usable providers have for `tier`, in provider order. */
export function tierPicks(providers: ProviderSummary[], models: ModelInfo[], tier: TierName): TierPick[] {
  return providers.filter(usable).flatMap((provider) =>
    provider.tiers[tier].map((family) => ({
      ...family,
      label: findModel(models, family.model)?.label ?? family.model,
      provider: provider.name,
    })),
  );
}

/** Providers with tier models that need a key before the builder can offer them. */
export function providersNeedingKeys(providers: ProviderSummary[]): ProviderSummary[] {
  return providers.filter((provider) => provider.keyStatus === "missing" && provider.error === null);
}

/** The user's own profiles from the setting's value; malformed entries are skipped. */
export function readOwnProfiles(value: JsonValue | undefined): OwnProfile[] {
  if (!Array.isArray(value)) return [];
  return value.filter(
    (item): item is OwnProfile & JsonValue =>
      typeof item === "object" &&
      item !== null &&
      !Array.isArray(item) &&
      typeof item.id === "string" &&
      typeof item.title === "string" &&
      typeof item.tiers === "object" &&
      item.tiers !== null,
  );
}

/** The id the engine gives an own profile, as `agent.modelProfile` names it. */
export function ownProfileKey(id: string): string {
  return OWN_SCOPE + id;
}

/** Whether a profile id names one of the user's own profiles. */
export function isOwnProfile(id: string): boolean {
  return id.startsWith(OWN_SCOPE);
}

/** The own profile a chosen profile id names, if it is one. */
export function ownProfileOf(profiles: OwnProfile[], chosen: string): OwnProfile | undefined {
  return isOwnProfile(chosen) ? profiles.find((p) => ownProfileKey(p.id) === chosen) : undefined;
}

function entries(value: string | string[] | undefined): string[] {
  if (value === undefined) return [];
  return typeof value === "string" ? [value] : value.filter((entry) => typeof entry === "string");
}

/** A draft to edit `profile`, or an empty one for a new profile. */
export function draftFrom(profile?: OwnProfile): ProfileDraft {
  return {
    id: profile?.id ?? null,
    title: profile?.title ?? "",
    description: profile?.description,
    tiers: {
      frontier: entries(profile?.tiers.frontier),
      standard: entries(profile?.tiers.standard),
      fast: entries(profile?.tiers.fast),
    },
  };
}

/**
 * A new draft that copies the models another profile resolves to now. A
 * model that is the newest of a provider's family becomes that family, so
 * the copy follows new releases as the original does.
 */
export function draftFromSummary(summary: ModelProfileSummary, providers: ProviderSummary[]): ProfileDraft {
  const families: TierModel[] = providers.flatMap((p) => TIER_NAMES.flatMap((tier) => p.tiers[tier]));
  const entry = (model: string | null) => (model === null ? [] : [families.find((family) => family.model === model)?.entry ?? model]);
  return {
    id: null,
    title: "",
    tiers: {
      frontier: entry(summary.frontier.model),
      standard: entry(summary.standard.model),
      fast: entry(summary.fast.model),
    },
  };
}

/** The draft with `tier` set to `entries`; none means the thread's provider serves it. */
export function setTier(draft: ProfileDraft, tier: TierName, entries: string[]): ProfileDraft {
  return { ...draft, tiers: { ...draft.tiers, [tier]: entries } };
}

/** The draft with `tier` set to one entry, or cleared when it already is that entry. */
export function toggleTier(draft: ProfileDraft, tier: TierName, entry: string): ProfileDraft {
  const chosen = draft.tiers[tier].length === 1 && draft.tiers[tier][0] === entry;
  return setTier(draft, tier, chosen ? [] : [entry]);
}

/** How the builder shows a tier entry that none of its picks offer. */
export function entryLabel(entry: string, models: ModelInfo[]): string {
  return findModel(models, entry)?.label ?? entry;
}

function providerName(entry: string, providers: ProviderSummary[]): string | undefined {
  const id = entry.slice(0, entry.indexOf(":"));
  return providers.find((provider) => provider.id === id)?.name;
}

/** A title from the providers the draft uses, for when the user types none. */
export function autoTitle(draft: ProfileDraft, providers: ProviderSummary[]): string {
  const names = [
    ...new Set(
      TIER_NAMES.flatMap((tier) => draft.tiers[tier].slice(0, 1))
        .map((entry) => providerName(entry, providers))
        .filter((name): name is string => name !== undefined),
    ),
  ];
  if (names.length === 0) return "My profile";
  if (names.length === 1) return names[0];
  return `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
}

/** Whether the engine will accept the draft: it needs at least one tier. */
export function canSave(draft: ProfileDraft): boolean {
  return TIER_NAMES.some((tier) => draft.tiers[tier].length > 0);
}

function slug(title: string): string {
  const words = title.toLowerCase().match(/[a-z0-9]+/g) ?? [];
  return words.join("-") || "profile";
}

function uniqueId(base: string, taken: Set<string>): string {
  if (!taken.has(base)) return base;
  let n = 2;
  while (taken.has(`${base}-${n}`)) n++;
  return `${base}-${n}`;
}

/** The setting's new list with the draft saved, and the saved profile. */
export function saveDraft(profiles: OwnProfile[], draft: ProfileDraft, providers: ProviderSummary[]): { profiles: OwnProfile[]; saved: OwnProfile } {
  const title = draft.title.trim() || autoTitle(draft, providers);
  const id = draft.id ?? uniqueId(slug(title), new Set(profiles.map((p) => p.id)));
  const tiers: OwnProfile["tiers"] = {};
  for (const tier of TIER_NAMES) {
    const list = draft.tiers[tier];
    if (list.length > 0) tiers[tier] = list.length === 1 ? list[0] : list;
  }
  const saved: OwnProfile = {
    id,
    title,
    ...(draft.description ? { description: draft.description } : {}),
    tiers,
  };
  const index = profiles.findIndex((p) => p.id === id);
  const next = index === -1 ? [...profiles, saved] : profiles.map((p, i) => (i === index ? saved : p));
  return { profiles: next, saved };
}

/** The setting's new list without the profile `id`. */
export function removeProfile(profiles: OwnProfile[], id: string): OwnProfile[] {
  return profiles.filter((profile) => profile.id !== id);
}
