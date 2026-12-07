// Each project's skills, as the Skills panel and the composer's `/` menu show them: fetched when a
// view first asks, and again whenever the engine says skills changed (a folder edited on disk, a
// skill turned off, an extension installed) or Muon regains focus.
import { useEffect } from "react";
import { create } from "zustand";
import { api, onEngineEvent } from "@/lib/api";
import type { ProjectId, SkillList } from "@/lib/protocol";

interface SkillsStore {
  lists: Record<ProjectId, SkillList>;
  /** Why the last fetch for a project failed. */
  errors: Record<ProjectId, string>;
}

export const useSkillsStore = create<SkillsStore>(() => ({ lists: {}, errors: {} }));

/** Projects some view shows the skills of, with how many views do. */
const watched = new Map<ProjectId, number>();
// Responses can arrive out of order; only each project's latest fetch is applied.
const latest = new Map<ProjectId, number>();
let fetches = 0;

/** Fetches `projectId`'s skills again; resolves once they're in the store. */
export async function refreshSkills(projectId: ProjectId): Promise<void> {
  const ticket = ++fetches;
  latest.set(projectId, ticket);
  try {
    const list = await api.listSkills(projectId);
    if (latest.get(projectId) !== ticket) return;
    useSkillsStore.setState((s) => ({ lists: { ...s.lists, [projectId]: list }, errors: omit(s.errors, projectId) }));
  } catch (err) {
    if (latest.get(projectId) !== ticket) return;
    useSkillsStore.setState((s) => ({ errors: { ...s.errors, [projectId]: String(err) } }));
  }
}

function omit<T>(record: Record<string, T>, key: string): Record<string, T> {
  const { [key]: _, ...rest } = record;
  return rest;
}

let listening = false;

/** Refetches the watched projects on the engine's news and on focus; set up once. */
function listen() {
  if (listening) return;
  listening = true;
  void onEngineEvent((event) => {
    if (event.type !== "skillsChanged" && event.type !== "extensionsChanged") return;
    const only = event.type === "skillsChanged" ? event.projectId : undefined;
    for (const projectId of watched.keys()) if (!only || only === projectId) void refreshSkills(projectId);
  });
  window.addEventListener("focus", () => {
    for (const projectId of watched.keys()) void refreshSkills(projectId);
  });
}

/** `projectId`'s skills, kept current while the calling view is mounted; null until fetched. */
export function useSkills(projectId: ProjectId | null): { list: SkillList | null; error: string | null } {
  const list = useSkillsStore((s) => (projectId ? (s.lists[projectId] ?? null) : null));
  const error = useSkillsStore((s) => (projectId ? (s.errors[projectId] ?? null) : null));
  useEffect(() => {
    if (!projectId) return;
    listen();
    watched.set(projectId, (watched.get(projectId) ?? 0) + 1);
    void refreshSkills(projectId);
    return () => {
      const count = (watched.get(projectId) ?? 1) - 1;
      if (count > 0) watched.set(projectId, count);
      else watched.delete(projectId);
    };
  }, [projectId]);
  return { list, error };
}
