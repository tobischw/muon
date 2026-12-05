// Widths of the resizable sidebars (Settings, Extensions), one per sidebar id; remembered across launches.
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";

export interface WidthLimits {
  min: number;
  max: number;
  initial: number;
}

/** A width the sidebar can take: whole pixels within its limits. No saved width gives the initial one. */
export function clampWidth(width: number | undefined, limits: WidthLimits): number {
  if (width === undefined || !Number.isFinite(width)) return limits.initial;
  return Math.round(Math.min(limits.max, Math.max(limits.min, width)));
}

interface SidebarWidthStore {
  widths: Record<string, number>;
  setWidth: (id: string, width: number) => void;
}

export const useSidebarWidths = create<SidebarWidthStore>()(
  persist((set) => ({ widths: {}, setWidth: (id, width) => set((s) => ({ widths: { ...s.widths, [id]: width } })) }), {
    name: "muon.sidebarWidths",
    storage: createJSONStorage(() => localStorage),
  }),
);
