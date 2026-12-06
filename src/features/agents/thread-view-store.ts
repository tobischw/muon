// Sidebar thread view state: remembered sort order and live search query.
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import type { ThreadSort } from "./thread-sort";

interface ThreadSortStore {
  sort: ThreadSort;
  setSort: (sort: ThreadSort) => void;
}

export const useThreadSort = create<ThreadSortStore>()(
  persist(
    (set) => ({
      sort: "newest",
      setSort: (sort) => set({ sort }),
    }),
    { name: "muon.threadSort", storage: createJSONStorage(() => localStorage) },
  ),
);

interface ThreadSearchStore {
  query: string;
  /** Whether the search row is shown. It stays shown while there's a query. */
  open: boolean;
  /** How many threads the query matches, as the tree last found; the search field shows it. */
  matches: number;
  setQuery: (query: string) => void;
  setOpen: (open: boolean) => void;
}

export const useThreadSearch = create<ThreadSearchStore>()((set) => ({
  query: "",
  open: false,
  matches: 0,
  setQuery: (query) => set({ query }),
  // Closing clears the query, so a hidden filter never hides threads.
  setOpen: (open) => set(open ? { open } : { open, query: "" }),
}));
