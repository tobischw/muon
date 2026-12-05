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
  setQuery: (query: string) => void;
}

export const useThreadSearch = create<ThreadSearchStore>()((set) => ({
  query: "",
  setQuery: (query) => set({ query }),
}));
