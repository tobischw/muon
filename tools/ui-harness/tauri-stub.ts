// Stands in for Tauri's IPC (`@tauri-apps/api/core` and `/event`, aliased here): there's no engine,
// so commands fail quietly, unless a page gave one a canned answer in `responses`, and events never
// arrive.
export const responses: Record<string, unknown> = {};

export async function invoke(command: string): Promise<unknown> {
  if (Object.hasOwn(responses, command)) return responses[command];
  throw new Error(`ui-harness: no engine for "${command}"`);
}

export async function addPluginListener(): Promise<{ unregister: () => Promise<void> }> {
  return { unregister: async () => {} };
}

export async function listen(): Promise<() => void> {
  return () => {};
}

export type UnlistenFn = () => void;

// The updater plugin imports these; nothing here calls them.
export class Resource {}
export class Channel {}
