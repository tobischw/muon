// The pinned card above the composer. Open or collapsed is one choice for every thread, as the
// process and task docks keep it; closed is per agent, since it depends on that agent's widgets.
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import type { AgentId } from "@/lib/protocol";
import { closeOn } from "./pinned";

interface PinnedDockStore {
  open: boolean;
  setOpen: (open: boolean) => void;
  /** Per agent, the widget versions showing when the user closed the card (see `isClosed`). */
  closed: Record<AgentId, string[]>;
  close: (agentId: AgentId, versions: string[]) => void;
  /** Forgets a close once something new reopened the card, so it doesn't hide again on its own. */
  forget: (agentId: AgentId) => void;
}

export const usePinnedDock = create<PinnedDockStore>()(
  persist(
    (set) => ({
      open: false,
      setOpen: (open) => set({ open }),
      closed: {},
      close: (agentId, versions) => set((s) => ({ closed: closeOn(s.closed, agentId, versions) })),
      forget: (agentId) =>
        set((s) =>
          agentId in s.closed ? { closed: Object.fromEntries(Object.entries(s.closed).filter(([id]) => id !== agentId)) } : s,
        ),
    }),
    { name: "muon.pinnedDock", storage: createJSONStorage(() => localStorage) },
  ),
);
