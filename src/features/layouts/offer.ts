// Which layout, if any, a project tab offers now: what its agents suggested, else what its files
// point at. Pure.
import type { LayoutProfileContribution, LayoutSpec, LayoutSuggestion } from "@/lib/protocol";
import { describeSpec } from "./describe";

export interface LayoutOffer {
  /** What "Not now" and applying remember: the profile, or the agent's own spec by its call. */
  key: string;
  title: string;
  /** What it changes, in one line. */
  description: string;
  /** The agent's reason; none when the project's files made the offer. */
  reason: string | null;
  spec: LayoutSpec;
}

export interface OfferInputs {
  /** Suggestions to consider, best first: the focused thread's, then the project context agent's. */
  suggestions: readonly LayoutSuggestion[];
  /** Profiles the project's files point at, in profile order (`UiContributions.layoutSuggestions`). */
  detected: readonly string[];
  profiles: readonly LayoutProfileContribution[];
  /** Keys the user applied or passed on in this project. */
  handled: ReadonlySet<string>;
  /** The tab still has the layout it started with. */
  untouched: boolean;
}

export const profileKey = (profileId: string) => `profile:${profileId}`;

export function offerKey(suggestion: LayoutSuggestion): string {
  return suggestion.profile ? profileKey(suggestion.profile) : `spec:${suggestion.id}`;
}

export function pickOffer({ suggestions, detected, profiles, handled, untouched }: OfferInputs): LayoutOffer | null {
  for (const suggestion of suggestions) {
    const offer = fromSuggestion(suggestion, profiles);
    if (offer && !handled.has(offer.key)) return offer;
  }
  // The files speak only for a tab nobody has arranged yet, and only once: passing on the first
  // profile they point at doesn't bring up the next.
  const first = detected.length > 0 ? profiles.find((p) => p.id === detected[0]) : undefined;
  if (!untouched || !first || handled.has(profileKey(first.id))) return null;
  return fromProfile(first, null);
}

export function fromProfile(profile: LayoutProfileContribution, reason: string | null): LayoutOffer {
  return { key: profileKey(profile.id), title: profile.title, description: profile.description, reason, spec: profile.spec };
}

/** Null for a profile that's gone (its extension was disabled). */
function fromSuggestion(suggestion: LayoutSuggestion, profiles: readonly LayoutProfileContribution[]): LayoutOffer | null {
  if (suggestion.profile) {
    const profile = profiles.find((p) => p.id === suggestion.profile);
    return profile ? fromProfile(profile, suggestion.reason) : null;
  }
  if (!suggestion.spec) return null;
  return { key: offerKey(suggestion), title: suggestion.title, description: describeSpec(suggestion.spec), reason: suggestion.reason, spec: suggestion.spec };
}

/** An agent as far as offers go. */
interface Suggester {
  info: { id: string; rootId: string; projectId: string; kind: string };
  layoutSuggestion: LayoutSuggestion | null;
}

/**
 * The suggestions a project tab weighs, best first: the focused thread's own, then those of the
 * project's context agents, newest first. Other threads' suggestions wait until they're focused.
 */
export function suggestionsFor(
  agents: Readonly<Record<string, Suggester>>,
  projectId: string | null,
  focusedAgentId: string | null,
): LayoutSuggestion[] {
  if (!projectId) return [];
  const root = focusedAgentId ? agents[focusedAgentId]?.info.rootId : undefined;
  const own = root ? agents[root]?.layoutSuggestion : null;
  const context = Object.values(agents)
    .filter((a) => a.info.projectId === projectId && a.info.kind === "context" && a.layoutSuggestion)
    .map((a) => a.layoutSuggestion!)
    .reverse();
  return own ? [own, ...context] : context;
}
