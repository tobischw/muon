// Which models the user picks to work with, so the picker can lead with them. Only messages the
// user sends count: subagents and smart model routing are the engine's choices, not theirs.
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import type { ModelInfo } from "@/lib/protocol";
import { findModel } from "./model";

export interface ModelUse {
  count: number;
  lastUsed: number;
}

/** How many models the picker lists first. */
export const FREQUENT_LIMIT = 3;

interface ModelUsageStore {
  uses: Record<string, ModelUse>;
  record: (model: string, at?: number) => void;
}

export const useModelUsage = create<ModelUsageStore>()(
  persist(
    (set) => ({
      uses: {},
      record: (model, at = Date.now()) =>
        set((s) => ({ uses: { ...s.uses, [model]: { count: (s.uses[model]?.count ?? 0) + 1, lastUsed: at } } })),
    }),
    { name: "muon.modelUsage", storage: createJSONStorage(() => localStorage) },
  ),
);

/** Counts a message the user sent with `model` chosen. */
export function recordModelUse(model: string): void {
  useModelUsage.getState().record(model);
}

/**
 * The listed, usable models the user sends with most, most used first (the more recent wins a
 * tie). Stored ids may be bare or qualified, so they're matched the way the picker matches them,
 * and two ids naming one model add up.
 */
export function frequentModels(
  uses: Readonly<Record<string, ModelUse>>,
  models: readonly ModelInfo[],
  limit = FREQUENT_LIMIT,
): ModelInfo[] {
  const byModel = new Map<ModelInfo, ModelUse>();
  for (const [id, use] of Object.entries(uses)) {
    const model = findModel(models, id);
    if (!model?.available) continue;
    const seen = byModel.get(model);
    byModel.set(model, seen ? { count: seen.count + use.count, lastUsed: Math.max(seen.lastUsed, use.lastUsed) } : use);
  }
  return [...byModel.entries()]
    .sort(([, a], [, b]) => b.count - a.count || b.lastUsed - a.lastUsed)
    .slice(0, limit)
    .map(([model]) => model);
}
