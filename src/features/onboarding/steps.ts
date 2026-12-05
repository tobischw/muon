// Which onboarding steps to show, and which provider the key step starts on. Pure.
import { isUsable } from "@/features/providers/model";
import type { ProviderSummary } from "@/lib/protocol";

export type Step = "welcome" | "key" | "defaults" | "folder";

/** Steps are planned once, so saving the key doesn't shift the ones after it. */
export function planSteps(hasKey: boolean, hasProjects: boolean): Step[] {
  const steps: Step[] = ["welcome"];
  if (!hasKey) steps.push("key");
  steps.push("defaults");
  if (!hasProjects) steps.push("folder");
  return steps;
}

/** The default model's provider if it's ready, else one with a key from the environment, else the default model's. */
export function initialChoice(providers: ProviderSummary[], modelProvider: string): ProviderSummary | undefined {
  const current = providers.find((p) => p.id === modelProvider);
  if (current && isUsable(current)) return current;
  return providers.find(isUsable) ?? current ?? providers[0];
}
