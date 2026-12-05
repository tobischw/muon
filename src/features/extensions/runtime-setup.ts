// Managed runtimes (uv, Node) being set up for extensions: what each extension's row says while Muon
// downloads one, and which runtime a "Retry" sets up again.
import type { EngineEvent, RuntimeProblem } from "@/lib/protocol";

type RuntimeSetupEvent = Extract<EngineEvent, { type: "runtimeSetup" }>;

export interface RuntimeSetup {
  runtime: string;
  /** 0–1, or null while the size is unknown. */
  fraction: number | null;
}

/** Setups under way, by extension id. A finished or failed one is dropped; failures show as problems. */
export function applyRuntimeSetup(setups: Record<string, RuntimeSetup>, event: RuntimeSetupEvent): Record<string, RuntimeSetup> {
  if (!event.extensionId) return setups;
  const { [event.extensionId]: _, ...rest } = setups;
  if (event.phase !== "downloading") return rest;
  const fraction = event.total > 0 ? Math.min(1, event.received / event.total) : null;
  return { ...rest, [event.extensionId]: { runtime: event.runtime, fraction } };
}

/** "Setting up uv…", with the percentage once it's known. */
export function setupLine(setup: RuntimeSetup): string {
  const percent = setup.fraction === null ? "" : ` ${Math.round(setup.fraction * 100)}%`;
  return `Setting up ${setup.runtime}…${percent}`;
}

/** The runtime a problem says couldn't be set up (contribution `runtimes.<name>`), for Retry. */
export function failedRuntime(problems: readonly RuntimeProblem[]): string | null {
  const problem = [...problems].reverse().find((p) => p.contribution.startsWith("runtimes."));
  return problem ? problem.contribution.slice("runtimes.".length) : null;
}
