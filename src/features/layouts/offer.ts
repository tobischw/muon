// Which layout, if any, a project tab offers now: what its agents or people suggested, else what
// its files point at. Pure.
import type { LayoutProfileContribution, LayoutSpec } from "@/lib/protocol";
import type { LayoutItem } from "@/store/agents";
import { describeSpec } from "./describe";

export interface LayoutOffer {
  /** What "Not now" and applying remember: the profile, or a spec by the call or share that made it. */
  key: string;
  title: string;
  /** What it changes, in one line. */
  description: string;
  /** The agent's reason; none when the project's files or a person made the offer. */
  reason: string | null;
  /** Where it came from. Only one the person picked themselves is worth suggesting to everyone. */
  source: "files" | "agent" | "person";
  spec: LayoutSpec;
}

export interface OfferInputs {
  /** Suggestions to consider, best first: the focused thread's, then the project context agent's. */
  suggestions: readonly LayoutItem[];
  /** Profiles the project's files point at, in profile order (`UiContributions.layoutSuggestions`). */
  detected: readonly string[];
  profiles: readonly LayoutProfileContribution[];
  /** Keys the user applied or passed on in this project. */
  handled: ReadonlySet<string>;
  /** The tab still has the layout it started with. */
  untouched: boolean;
}

export const profileKey = (profileId: string) => `profile:${profileId}`;

/**
 * An agent's profile is remembered by the profile, so it isn't offered again however it comes up;
 * a person's suggestion by itself, since they chose to bring it up.
 */
export function offerKey(item: LayoutItem): string {
  if (item.person) return `shared:${item.suggestion.id}`;
  return item.suggestion.profile ? profileKey(item.suggestion.profile) : `spec:${item.suggestion.id}`;
}

export function pickOffer({ suggestions, detected, profiles, handled, untouched }: OfferInputs): LayoutOffer | null {
  for (const item of suggestions) {
    const offer = offerOf(item, profiles);
    if (offer && !handled.has(offer.key)) return offer;
  }
  // The files speak only for a tab nobody has arranged yet, and only once: passing on the first
  // profile they point at doesn't bring up the next.
  const first = detected.length > 0 ? profiles.find((p) => p.id === detected[0]) : undefined;
  if (!untouched || !first || handled.has(profileKey(first.id))) return null;
  return fromProfile(first);
}

/** A profile picked from the project's files, or by hand. */
export function fromProfile(profile: LayoutProfileContribution): LayoutOffer {
  return { key: profileKey(profile.id), title: profile.title, description: profile.description, reason: null, source: "files", spec: profile.spec };
}

/** What a suggestion offers. Null for a profile that's gone (its extension was disabled) with no spec to fall back on. */
export function offerOf(item: LayoutItem, profiles: readonly LayoutProfileContribution[]): LayoutOffer | null {
  const { suggestion } = item;
  const source = item.person ? "person" : "agent";
  const reason = suggestion.reason || null;
  const profile = suggestion.profile ? profiles.find((p) => p.id === suggestion.profile) : undefined;
  if (profile) return { ...fromProfile(profile), key: offerKey(item), reason, source };
  if (!suggestion.spec) return null;
  return { key: offerKey(item), title: suggestion.title, description: describeSpec(suggestion.spec), reason, source, spec: suggestion.spec };
}

/** An agent as far as offers go. */
interface Suggester {
  info: { id: string; rootId: string; projectId: string; kind: string };
  layoutSuggestion: LayoutItem | null;
}

/**
 * The suggestions a project tab weighs, best first: the focused thread's own, then those of the
 * project's context agents, newest first. Other threads' suggestions wait until they're focused.
 */
export function suggestionsFor(
  agents: Readonly<Record<string, Suggester>>,
  projectId: string | null,
  focusedAgentId: string | null,
): LayoutItem[] {
  if (!projectId) return [];
  const root = focusedAgentId ? agents[focusedAgentId]?.info.rootId : undefined;
  const own = root ? agents[root]?.layoutSuggestion : null;
  const context = Object.values(agents)
    .filter((a) => a.info.projectId === projectId && a.info.kind === "context" && a.layoutSuggestion)
    .map((a) => a.layoutSuggestion!)
    .reverse();
  return own ? [own, ...context] : context;
}
