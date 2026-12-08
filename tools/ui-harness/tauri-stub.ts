// Stands in for Tauri's IPC (`@tauri-apps/api/core` and `/event`, aliased here): there's no engine,
// so commands fail quietly, unless a page gave one a canned answer in `responses` (a value, or a
// function of the command's arguments), and events never arrive.
export const responses: Record<string, unknown> = {};

export async function invoke(command: string, args: Record<string, unknown> = {}): Promise<unknown> {
  if (!Object.hasOwn(responses, command)) throw new Error(`ui-harness: no engine for "${command}"`);
  const answer = responses[command];
  return typeof answer === "function" ? answer(args) : answer;
}

export async function addPluginListener(): Promise<{ unregister: () => Promise<void> }> {
  return { unregister: async () => {} };
}

export async function listen(): Promise<() => void> {
  return () => {};
}

// Popped-out windows talk to the main one with this; the harness has only one window.
export async function emitTo(): Promise<void> {}

export type UnlistenFn = () => void;

// The updater plugin imports these; nothing here calls them.
export class Resource {}
export class Channel {}
