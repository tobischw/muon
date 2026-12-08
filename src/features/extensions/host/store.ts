// What extension frames put into Muon's own UI: status-item text, badges on their sidebar panels,
// commands `main` pages register at runtime, and which lazy `main` pages have been started. ⌘K
// (WP-D) reads `commands` through `visibleRuntimeCommands` and runs them with `runRuntimeCommand`.
import { create } from "zustand";
import type { RuntimeCommand } from "@/lib/extension-host-api";

/** A command a `main` page registered, as ⌘K lists it. */
export interface RegisteredCommand extends RuntimeCommand {
  extensionId: string;
  /** `<extensionId>.<id>`, like manifest commands. */
  qualifiedId: string;
}

interface ExtensionHostStore {
  /** Status item text by `<extensionId>/<itemId>`; absent while hidden. */
  statusTexts: Record<string, string>;
  /** Counts on extension panels' activity bar icons, by `<extensionId>/<panelId>`; absent at 0. */
  badges: Record<string, number>;
  /** In the order they were registered. Removed when their page goes away. */
  commands: RegisteredCommand[];
  /** Extensions whose `main` page should be running though its activation is lazy. */
  startedMains: Record<string, true>;
}

export const useExtensionHost = create<ExtensionHostStore>(() => ({ statusTexts: {}, badges: {}, commands: [], startedMains: {} }));

export const statusKey = (extensionId: string, itemId: string) => `${extensionId}/${itemId}`;

export function setStatusText(extensionId: string, itemId: string, text: string | null): void {
  useExtensionHost.setState((s) => {
    const statusTexts = { ...s.statusTexts };
    const key = statusKey(extensionId, itemId);
    if (text) statusTexts[key] = text;
    else delete statusTexts[key];
    return { statusTexts };
  });
}

/** The largest count a badge takes; the bar shows 99+ above 99 anyway. */
const MAX_BADGE = 999;

export function setBadge(extensionId: string, panelId: string, count: number): void {
  useExtensionHost.setState((s) => {
    const badges = { ...s.badges };
    const key = statusKey(extensionId, panelId);
    const n = Math.min(Math.max(Math.floor(count), 0), MAX_BADGE);
    if (n > 0) badges[key] = n;
    else delete badges[key];
    return { badges };
  });
}

/** Local ids: letters, digits, `.`, `-` and `_`, so the qualified id stays unambiguous. */
export const RUNTIME_COMMAND_ID = /^[A-Za-z0-9][\w.-]{0,63}$/;

export function registerCommand(extensionId: string, command: RuntimeCommand): void {
  const registered: RegisteredCommand = { ...command, extensionId, qualifiedId: `${extensionId}.${command.id}` };
  useExtensionHost.setState((s) => ({
    commands: [...s.commands.filter((c) => c.qualifiedId !== registered.qualifiedId), registered],
  }));
}

export function unregisterCommand(extensionId: string, id: string): void {
  const qualifiedId = `${extensionId}.${id}`;
  useExtensionHost.setState((s) => ({ commands: s.commands.filter((c) => c.qualifiedId !== qualifiedId) }));
}

/** When an extension's `main` page goes away, so do its commands and status text. */
export function forgetExtension(extensionId: string): void {
  useExtensionHost.setState((s) => ({
    commands: s.commands.filter((c) => c.extensionId !== extensionId),
    statusTexts: Object.fromEntries(Object.entries(s.statusTexts).filter(([key]) => !key.startsWith(`${extensionId}/`))),
  }));
}

export function startMain(extensionId: string): void {
  if (useExtensionHost.getState().startedMains[extensionId]) return;
  useExtensionHost.setState((s) => ({ startedMains: { ...s.startedMains, [extensionId]: true } }));
}

/** The registered commands ⌘K shows now, given what's in front. */
export function visibleRuntimeCommands(
  commands: readonly RegisteredCommand[],
  context: { hasThread: boolean; hasProject: boolean },
): RegisteredCommand[] {
  return commands.filter((c) => (c.when === "thread" ? context.hasThread : c.when === "project" ? context.hasProject : true));
}
