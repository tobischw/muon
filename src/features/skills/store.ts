// Each project's skills, as the Skills panel and the composer's `/` menu show them: fetched when a
// view first asks, and again whenever the engine says skills changed (a folder edited on disk, a
// skill turned off, an extension installed) or Muon regains focus. Without a project (a new
// project's composer), the user's own skills and the extensions'.
import { useEffect } from "react";
import { create } from "zustand";
import { api, onEngineEvent } from "@/lib/api";
import type { ProjectId, SkillList } from "@/lib/protocol";

/** Where the lists are kept: by project, and `""` for none. */
type ListKey = ProjectId | "";

interface SkillsStore {
  lists: Record<ListKey, SkillList>;
  /** Why the last fetch failed. */
  errors: Record<ListKey, string>;
}

export const useSkillsStore = create<SkillsStore>(() => ({ lists: {}, errors: {} }));

/** Lists some view shows, with how many views do. */
const watched = new Map<ListKey, number>();
// Responses can arrive out of order; only each list's latest fetch is applied.
const latest = new Map<ListKey, number>();
let fetches = 0;

/** Fetches a project's skills again (`null`: a new project's); resolves once they're in the store. */
export async function refreshSkills(projectId: ProjectId | null): Promise<void> {
  const key: ListKey = projectId ?? "";
  const ticket = ++fetches;
  latest.set(key, ticket);
  try {
    const list = await api.listSkills(projectId);
    if (latest.get(key) !== ticket) return;
    useSkillsStore.setState((s) => ({ lists: { ...s.lists, [key]: list }, errors: without(s.errors, key) }));
  } catch (err) {
    if (latest.get(key) !== ticket) return;
    useSkillsStore.setState((s) => ({ errors: { ...s.errors, [key]: String(err) } }));
  }
}

function without<T>(record: Record<string, T>, key: string): Record<string, T> {
  const rest = { ...record };
  delete rest[key];
  return rest;
}

let listening = false;

/** Refetches the watched lists on the engine's news and on focus; set up once. */
function listen() {
  if (listening) return;
  listening = true;
  void onEngineEvent((event) => {
    if (event.type !== "skillsChanged" && event.type !== "extensionsChanged") return;
    const only = event.type === "skillsChanged" ? event.projectId : undefined;
    for (const key of watched.keys()) if (!only || only === key) void refreshSkills(key || null);
  });
  window.addEventListener("focus", () => {
    for (const key of watched.keys()) void refreshSkills(key || null);
  });
}

/** A project's skills (`null`: a new project's), kept current while the calling view is mounted. */
export function useSkills(projectId: ProjectId | null): { list: SkillList | null; error: string | null } {
  const key: ListKey = projectId ?? "";
  const list = useSkillsStore((s) => s.lists[key] ?? null);
  const error = useSkillsStore((s) => s.errors[key] ?? null);
  useEffect(() => {
    listen();
    watched.set(key, (watched.get(key) ?? 0) + 1);
    void refreshSkills(key || null);
    return () => {
      const count = (watched.get(key) ?? 1) - 1;
      if (count > 0) watched.set(key, count);
      else watched.delete(key);
    };
  }, [key]);
  return { list, error };
}
