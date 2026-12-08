// Every live extension frame, and what crosses between them and the app: agent and project events
// to frames that subscribed, theme and setting changes to all, code commands and hook calls to
// `main` pages.
import { toast } from "sonner";
import { api, onAgentEvent, onEngineEvent } from "@/lib/api";
import type { CodeHookRegistration, EngineEvent, Envelope, HookEvent, HookOutput, JsonValue } from "@/lib/protocol";
import { HOST_LIMITS } from "@/lib/extension-host-api";
import { isMainWindow } from "@/features/popout/window-mode";
import { usePreferences } from "@/features/preferences/store";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import { toEventsLite, toProjectEventLite } from "./agent-summary";
import type { FrameBridge } from "./bridge";
import { forgetProjectScopes, inScope, knownProjectScope } from "./project-scope";
import { forgetExtension, startMain, type RegisteredCommand } from "./store";
import { followTheme } from "./theme";

/** The longest a hook may run (hooks/mod.rs MAX_TIMEOUT); the engine's own timeout comes first. */
const HOOK_TIMEOUT_MS = 600_000;
/** How long a command waits for a lazy `main` page to start. */
const MAIN_START_TIMEOUT_MS = HOST_LIMITS.initTimeoutMs + 2_000;
/** A command handler may take a while (e.g. a network round trip). */
const COMMAND_TIMEOUT_MS = 60_000;

const frames = new Set<FrameBridge>();
const agentSubscribers = new Set<FrameBridge>();
/** Ready `main` pages by extension id. */
const mains = new Map<string, FrameBridge>();
const mainWaiters = new Map<string, ((bridge: FrameBridge) => void)[]>();
/** Code hooks each `main` page registered, by extension id. */
const hookRegistrations = new Map<string, CodeHookRegistration[]>();
let nextRegistration = 1;

/** Adds a frame once it answered `init`. Returns the function that removes it. */
export function addFrame(bridge: FrameBridge): () => void {
  frames.add(bridge);
  const { extensionId, surface } = bridge.identity;
  if (surface === "main") {
    mains.set(extensionId, bridge);
    for (const resolve of mainWaiters.get(extensionId) ?? []) resolve(bridge);
    mainWaiters.delete(extensionId);
  }
  return () => {
    frames.delete(bridge);
    agentSubscribers.delete(bridge);
    if (mains.get(extensionId) !== bridge) return;
    mains.delete(extensionId);
    forgetExtension(extensionId);
    void setCodeHooks(extensionId, []);
  };
}

export function setAgentSubscription(bridge: FrameBridge, on: boolean): void {
  if (on) agentSubscribers.add(bridge);
  else agentSubscribers.delete(bridge);
}

// ---- Code hooks ----------------------------------------------------------------

async function setCodeHooks(extensionId: string, hooks: CodeHookRegistration[]): Promise<void> {
  if (hooks.length === 0) hookRegistrations.delete(extensionId);
  else hookRegistrations.set(extensionId, hooks);
  try {
    await api.extensionSetCodeHooks(extensionId, hooks);
  } catch (err) {
    // Clearing fails only if the engine doesn't know the extension any more, which is fine.
    if (hooks.length > 0) throw err;
  }
}

/** `muon.hooks.on`: the engine checks the permission again. */
export async function addCodeHook(extensionId: string, event: HookEvent, matcher: string | null): Promise<string> {
  const registrationId = `hook-${nextRegistration++}`;
  const hooks = [...(hookRegistrations.get(extensionId) ?? []), { id: registrationId, event, matcher }];
  await setCodeHooks(extensionId, hooks);
  return registrationId;
}

export async function removeCodeHook(extensionId: string, registrationId: string): Promise<void> {
  const hooks = (hookRegistrations.get(extensionId) ?? []).filter((h) => h.id !== registrationId);
  await setCodeHooks(extensionId, hooks);
}

/** A fresh `main` page starts with no hooks, whatever an earlier page (or app session) left. */
export function clearCodeHooks(extensionId: string): Promise<void> {
  return setCodeHooks(extensionId, []);
}

async function runHook(event: Extract<EngineEvent, { type: "extensionHookCall" }>): Promise<void> {
  const main = mains.get(event.extensionId);
  let output: HookOutput | null = null;
  if (main) {
    try {
      // A handler that returns nothing means "proceed".
      output = (await main.call("hook", { registrationId: event.registrationId, input: event.input }, HOOK_TIMEOUT_MS)) ?? {};
    } catch {
      output = null;
    }
  }
  // A late answer is refused once the engine timed out; nothing to do about it.
  await api.extensionHookResult(event.callId, output).catch(() => {});
}

// ---- Commands --------------------------------------------------------------------

function mainReady(extensionId: string): Promise<FrameBridge> {
  const ready = mains.get(extensionId);
  if (ready) return Promise.resolve(ready);
  // Background pages run once per app, in the main window (see ExtensionHost).
  if (!isMainWindow()) return Promise.reject(new Error("Run it from the main window"));
  startMain(extensionId);
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      mainWaiters.set(extensionId, (mainWaiters.get(extensionId) ?? []).filter((r) => r !== settle));
      reject(new Error("Its background page didn't start"));
    }, MAIN_START_TIMEOUT_MS);
    const settle = (bridge: FrameBridge) => {
      clearTimeout(timer);
      resolve(bridge);
    };
    mainWaiters.set(extensionId, [...(mainWaiters.get(extensionId) ?? []), settle]);
  });
}

/** Runs a `code` command (or a registered one) in the extension's `main` page, starting it if needed. */
export async function runCodeCommand(extensionId: string, name: string, args: JsonValue = null): Promise<JsonValue> {
  const main = await mainReady(extensionId);
  return main.call("command", { name, args }, COMMAND_TIMEOUT_MS);
}

/** Runs a command a `main` page registered, from ⌘K; failures become a toast. */
export async function runRuntimeCommand(command: RegisteredCommand): Promise<void> {
  try {
    await runCodeCommand(command.extensionId, command.id);
  } catch (err) {
    toast.error(`${command.title} failed`, { description: err instanceof Error ? err.message : String(err) });
  }
}

// ---- Events to frames ----------------------------------------------------------------

function forwardAgentEvent(env: Envelope): void {
  if (agentSubscribers.size === 0) return;
  // Read the agent after the store has folded this event in.
  setTimeout(() => {
    const agent = useAgents.getState().agents[env.agentId];
    if (!agent) return;
    const models = useWorkspace.getState().models;
    for (const bridge of agentSubscribers) {
      if (!inScope(knownProjectScope(bridge.identity.extensionId), agent.info.projectId)) continue;
      const transcripts = bridge.identity.granted.includes("transcripts:read");
      for (const lite of toEventsLite(env.event, agent, models, transcripts)) bridge.emit("agentEvent", lite);
    }
  }, 0);
}

/** A project's files, memory, context or skills changed: subscribers that see the project hear which. */
function forwardProjectEvent(event: EngineEvent): void {
  if (agentSubscribers.size === 0) return;
  const lite = toProjectEventLite(event, (agentId) => useAgents.getState().agents[agentId]?.info.projectId);
  if (!lite || !("projectId" in lite)) return;
  for (const bridge of agentSubscribers) {
    if (lite.projectId !== null && !inScope(knownProjectScope(bridge.identity.extensionId), lite.projectId)) continue;
    bridge.emit("agentEvent", lite);
  }
}

function forwardSettingChanges(): () => void {
  return usePreferences.subscribe((state, previous) => {
    const values = state.prefs?.values;
    const before = previous.prefs?.values;
    if (!values || values === before) return;
    for (const [key, value] of Object.entries(values)) {
      if (before && JSON.stringify(before[key]) === JSON.stringify(value)) continue;
      for (const bridge of frames) {
        const { ownSettings, granted } = bridge.identity;
        if (ownSettings.includes(key) || granted.includes("settings:write")) bridge.emit("settingChanged", { key, value });
      }
    }
  });
}

/** Starts forwarding app events to frames. Call once at the app root; returns the stop function. */
export async function followHostEvents(): Promise<() => void> {
  const stopTheme = followTheme((theme) => {
    for (const bridge of frames) bridge.emit("theme", theme);
  });
  const stopSettings = forwardSettingChanges();
  const stopAgents = await onAgentEvent(forwardAgentEvent);
  const stopEngine = await onEngineEvent((event) => {
    // Answered where the `main` pages run; a pop-out would answer first, with no handler.
    if (event.type === "extensionHookCall" && isMainWindow()) void runHook(event);
    if (event.type === "extensionsChanged") forgetProjectScopes();
    forwardProjectEvent(event);
  });
  // A project opened or closed changes which agents each extension may see.
  const stopProjects = useWorkspace.subscribe((state, previous) => {
    if (state.projects !== previous.projects) forgetProjectScopes();
  });
  return () => {
    stopTheme();
    stopSettings();
    stopAgents();
    stopEngine();
    stopProjects();
  };
}
