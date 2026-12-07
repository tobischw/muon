// Pure helpers for providers and their models: matching ids, grouping for pickers, labels.
import type { KeyStatus, ModelInfo, ProviderSummary } from "@/lib/protocol";

/** The Settings category that lists providers and their keys. */
export const PROVIDERS = "Providers";

/** What the Providers page answers to in search. */
export const PROVIDERS_TERMS = "providers api key keys account anthropic claude openai chatgpt gpt gemini google models credit balance usage rate limits key command auth.command apikeyhelper password manager 1password keychain vault";

/** The provider that bare model ids (from before providers existed) belong to. */
export const DEFAULT_PROVIDER_ID = "anthropic";

/** The engine setting that lets subagents run on smaller models of the thread's provider. */
export const SMART_MODELS_SETTING = "agent.smartModels";

/** Pickers show a filter field once there are more models than this. */
export const FILTER_THRESHOLD = 10;

function qualifiedId(model: ModelInfo): string {
  const prefix = `${model.providerId}:`;
  return model.id.startsWith(prefix) ? model.id : prefix + model.id;
}

/**
 * Whether `id` names `model`. Stored ids may be qualified (`openai:gpt-5`) or bare, and a bare
 * one from before providers existed (`claude-opus-5-5`) means the Anthropic model.
 */
export function isModel(model: ModelInfo, id: string): boolean {
  const qualified = qualifiedId(model);
  if (id === model.id || id === qualified) return true;
  return model.providerId === DEFAULT_PROVIDER_ID && `${DEFAULT_PROVIDER_ID}:${id}` === qualified;
}

export function findModel(models: readonly ModelInfo[], id: string): ModelInfo | undefined {
  return models.find((m) => isModel(m, id));
}

export interface ModelGroup {
  providerId: string;
  provider: string;
  models: ModelInfo[];
}

/**
 * Models grouped by provider, in the order providers first appear. Within a group, curated
 * models (those with a note) come before ones listed live from the provider's API.
 */
export function groupByProvider(models: ModelInfo[]): ModelGroup[] {
  const groups = new Map<string, ModelGroup>();
  for (const m of models) {
    const group = groups.get(m.providerId) ?? { providerId: m.providerId, provider: m.provider, models: [] };
    group.models.push(m);
    groups.set(m.providerId, group);
  }
  return [...groups.values()].map((g) => ({ ...g, models: curatedFirst(g.models) }));
}

/** The groups without `models` (listed elsewhere), dropping groups left empty. */
export function withoutModels(groups: readonly ModelGroup[], models: readonly ModelInfo[]): ModelGroup[] {
  if (models.length === 0) return [...groups];
  return groups
    .map((g) => ({ ...g, models: g.models.filter((m) => !models.includes(m)) }))
    .filter((g) => g.models.length > 0);
}

function curatedFirst(models: ModelInfo[]): ModelInfo[] {
  return [...models.filter((m) => m.note), ...models.filter((m) => !m.note)];
}

/** The model to default to when a provider is chosen: its first curated one. */
export function preferredModel(provider: ProviderSummary): ModelInfo | undefined {
  return curatedFirst(provider.models)[0];
}

/**
 * `id` if it names a model that can be used now; otherwise the first usable model, curated ones
 * first. Onboarding starts before there's a key, so its default model is empty until one is added.
 */
export function usableModelId(models: readonly ModelInfo[], id: string): string {
  if (findModel(models, id)?.available) return id;
  const available = models.filter((m) => m.available);
  return (available.find((m) => m.note) ?? available[0])?.id ?? id;
}

/** Short text for where a provider's key comes from. */
export function keyStatusLabel(status: KeyStatus, keyEnv: string | null): string {
  switch (status) {
    case "saved":
      return "Key saved";
    case "env":
      return keyEnv ? `From $${keyEnv}` : "From environment";
    case "command":
      return "From a command";
    case "missing":
      return "No key";
    case "notNeeded":
      return "Local";
  }
}

/** The provider can be used: it has a key, or needs none. Broken files never can. */
export function isUsable(provider: ProviderSummary): boolean {
  return provider.error === null && provider.keyStatus !== "missing";
}

/**
 * A short name for the model an agent ran on, when it isn't its thread's model: the label without
 * the leading words both share ("Claude Haiku 5.5" next to "Claude Opus 5.5" is "Haiku 5.5").
 * Null when they're the same model.
 */
export function routedModelLabel(models: ModelInfo[], model: string, threadModel: string): string | null {
  const own = findModel(models, model);
  const thread = findModel(models, threadModel);
  if (model === threadModel || (own && own === thread)) return null;
  const label = own?.label ?? model.slice(model.indexOf(":") + 1);
  const words = label.split(" ");
  const threadWords = thread?.label.split(" ") ?? [];
  let shared = 0;
  while (shared < words.length - 1 && words[shared] === threadWords[shared]) shared++;
  return words.slice(shared).join(" ");
}

/**
 * The provider of the model an agent ran on, when it isn't its thread's provider (a model profile
 * can mix them): its name, or its id when the model isn't listed. Null for the same provider.
 */
export function routedProvider(models: ModelInfo[], model: string, threadModel: string): string | null {
  const providerId = (id: string) => findModel(models, id)?.providerId ?? (id.includes(":") ? id.slice(0, id.indexOf(":")) : DEFAULT_PROVIDER_ID);
  const own = providerId(model);
  if (own === providerId(threadModel)) return null;
  return findModel(models, model)?.provider ?? own;
}

/** Tooltip words for the model an agent ran on, never its raw id: "Ran on Haiku 5.5 · Anthropic". */
export function ranOnText(models: ModelInfo[], model: string, label: string): string {
  const provider = findModel(models, model)?.provider;
  return provider ? `Ran on ${label} · ${provider}` : `Ran on ${label}`;
}
