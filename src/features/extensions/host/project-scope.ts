// Which projects' agents an extension may see: those of the open projects it's on in, as the engine
// says. An extension turned off in a project neither lists, reads nor hears about its agents. The
// engine checks again for calls that act on an agent.
import { api } from "@/lib/api";
import type { ProjectId } from "@/lib/protocol";

type Scope = ReadonlySet<ProjectId>;

const known = new Map<string, Scope>();
const loading = new Map<string, Promise<Scope>>();
/** Bumped by `forgetProjectScopes`, so a load that started before it isn't kept. */
let epoch = 0;

/** Whether an agent of `projectId` is visible in `scope`. Unknown scope shows nothing. */
export function inScope(scope: Scope | undefined, projectId: ProjectId): boolean {
  return scope?.has(projectId) ?? false;
}

/** The projects `extensionId` is on in, asking the engine when it isn't known. */
export function projectScope(extensionId: string): Promise<Scope> {
  const cached = known.get(extensionId);
  if (cached) return Promise.resolve(cached);
  const pending = loading.get(extensionId);
  if (pending) return pending;
  const started = epoch;
  const load = api.extensionProjects(extensionId).then(
    (projects) => {
      const scope: Scope = new Set(projects);
      if (started === epoch) known.set(extensionId, scope);
      return scope;
    },
    (): Scope => new Set(),
  );
  const tracked = load.finally(() => {
    if (loading.get(extensionId) === tracked) loading.delete(extensionId);
  });
  loading.set(extensionId, tracked);
  return tracked;
}

/** The scope if it's known now, for events that can't wait; starts loading it otherwise. */
export function knownProjectScope(extensionId: string): Scope | undefined {
  const scope = known.get(extensionId);
  if (!scope) void projectScope(extensionId);
  return scope;
}

/** Extensions or projects changed: ask again, for the extensions asked about so far. */
export function forgetProjectScopes(): void {
  const ids = [...known.keys(), ...loading.keys()];
  epoch++;
  known.clear();
  loading.clear();
  for (const id of new Set(ids)) void projectScope(id);
}
