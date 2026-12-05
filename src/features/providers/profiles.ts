// Model profiles for the picker: what each tier resolves to now, in words, and which keys are missing.
import type { ModelInfo, ModelProfileSummary, ProviderSummary } from "@/lib/protocol";
import { findModel } from "./model";

/** Which models smart models use for each tier. */
export const MODEL_PROFILE_SETTING = "agent.modelProfile";

/** The default: tiers come from the thread's own provider. */
export const THREAD_PROFILE = "thread";

const TIERS = [
  ["frontier", "Hard work"],
  ["standard", "Everyday"],
  ["fast", "Quick"],
] as const;

export interface ProfileOption {
  id: string;
  title: string;
  /** What each tier resolves to: "Hard work: Claude Opus 5.5 · Everyday: …". */
  detail: string;
  /** Providers whose key the profile needs before it can be chosen, in order. */
  needsKeys: { id: string; name: string }[];
}

/** The default option, then each profile with its tiers in words. */
export function profileOptions(profiles: ModelProfileSummary[], models: ModelInfo[], providers: ProviderSummary[]): ProfileOption[] {
  const thread: ProfileOption = {
    id: THREAD_PROFILE,
    title: "Follow the thread's provider",
    detail: "Smaller models from the thread's own provider",
    needsKeys: [],
  };
  return [thread, ...profiles.map((p) => toOption(p, models, providers))];
}

function toOption(profile: ModelProfileSummary, models: ModelInfo[], providers: ProviderSummary[]): ProfileOption {
  const parts: string[] = [];
  const missing = new Set<string>();
  for (const [tier, name] of TIERS) {
    const choice = profile[tier];
    if (choice.model) parts.push(`${name}: ${modelLabel(models, choice.model)}`);
    choice.needsKeys.forEach((id) => missing.add(id));
  }
  const providerName = (id: string) => providers.find((p) => p.id === id)?.name ?? id;
  return {
    id: profile.id,
    title: profile.title,
    detail: parts.join(" · "),
    needsKeys: [...missing].map((id) => ({ id, name: providerName(id) })),
  };
}

function modelLabel(models: ModelInfo[], id: string): string {
  return findModel(models, id)?.label ?? id.slice(id.indexOf(":") + 1);
}

/** "Needs a Gemini key", "Needs an OpenAI key", "Needs Gemini and OpenAI keys". */
export function needsKeyText(names: string[]): string {
  if (names.length === 1) {
    const [name] = names;
    return `Needs ${/^[aeiou]/i.test(name) ? "an" : "a"} ${name} key`;
  }
  return `Needs ${names.slice(0, -1).join(", ")} and ${names[names.length - 1]} keys`;
}

/** The chosen option; an id that's gone (an extension turned off) means following the thread's provider. */
export function chosenProfile(options: ProfileOption[], value: string): ProfileOption {
  return options.find((o) => o.id === value) ?? options[0];
}
