// Cached file lists per thread worktree, shared by the Files panel and file-link detection.
import { create } from "zustand";
import { api } from "@/lib/api";
import type { AgentId } from "@/lib/protocol";

interface FileIndexEntry {
  /** The worktree version this list was loaded for. */
  version: number;
  files: string[];
  set: ReadonlySet<string>;
}

interface FileIndexStore {
  byThread: Record<AgentId, FileIndexEntry>;
  errors: Record<AgentId, string>;
  /**
   * Loads the list unless the list for this version is cached. One load per thread at a time:
   * versions asked for meanwhile load once, after it.
   */
  ensure: (threadId: AgentId, version: number) => void;
}

/** Per thread loading now, the latest version asked for while it does. */
const loading = new Map<AgentId, number>();

export const useFileIndex = create<FileIndexStore>((set, get) => ({
  byThread: {},
  errors: {},
  ensure: (threadId, version) => {
    if (get().byThread[threadId]?.version === version) return;
    if (loading.has(threadId)) {
      loading.set(threadId, version);
      return;
    }
    loading.set(threadId, version);
    api
      .listFiles(threadId)
      .then((files) =>
        set((s) => ({ byThread: { ...s.byThread, [threadId]: { version, files, set: new Set(files) } } })),
      )
      .catch((err: unknown) => set((s) => ({ errors: { ...s.errors, [threadId]: String(err) } })))
      .finally(() => {
        const wanted = loading.get(threadId);
        loading.delete(threadId);
        if (wanted !== undefined && wanted !== version) get().ensure(threadId, wanted);
      });
  },
}));
