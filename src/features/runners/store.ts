// The runners and their connection states, kept current by `runnerStatus` engine events.
import type { UnlistenFn } from "@tauri-apps/api/event";
import { create } from "zustand";
import { useShallow } from "zustand/react/shallow";
import { api, onEngineEvent } from "@/lib/api";
import type { RunnerId, RunnerSummary } from "@/lib/protocol";
import { NO_RUNNERS, reduceRunners, remoteRunners, type RunnersAction, type RunnersState } from "./runners";

export const useRunners = create<RunnersState>(() => NO_RUNNERS);

function dispatch(action: RunnersAction): void {
  useRunners.setState((state) => reduceRunners(state, action));
}

export async function loadRunners(): Promise<void> {
  dispatch({ type: "loaded", runners: await api.listRunners() });
}

/** Loads the runners and follows their status changes. Resolves to the unlisten function. */
export async function followRunners(): Promise<UnlistenFn> {
  const unlisten = await onEngineEvent((event) => {
    if (event.type === "runnerStatus") dispatch({ type: "status", runner: event.runner });
  });
  await loadRunners().catch(() => {});
  return unlisten;
}

/** Pairs with a runner. Throws the engine's reason (unreachable, token refused) for the form to show. */
export async function addRunner(name: string, url: string, token: string): Promise<RunnerSummary> {
  const runner = await api.addRunner(name, url, token);
  dispatch({ type: "status", runner });
  return runner;
}

export async function removeRunner(id: RunnerId): Promise<void> {
  await api.removeRunner(id);
  dispatch({ type: "removed", id });
}

export async function setDefaultRunner(id: RunnerId): Promise<void> {
  await api.setDefaultRunner(id);
  dispatch({ type: "defaultSet", id });
}

/** The runner a thread runs on; undefined for this Mac's threads, or before the list loads. */
export function useRunner(id: RunnerId | undefined): RunnerSummary | undefined {
  return useRunners((s) => (id === undefined ? undefined : s.list.find((r) => r.id === id)));
}

export function useRemoteRunners(): RunnerSummary[] {
  return useRunners(useShallow((s) => remoteRunners(s.list)));
}
