// What each host method does once the bridge has checked it (docs/extensions-design.md §8, §19).
// Reads come from the app's stores; anything that acts goes through the engine's extension
// commands, which check the permission again.
import { toast } from "sonner";
import { ask } from "@tauri-apps/plugin-dialog";
import { api } from "@/lib/api";
import type { HookEvent, JsonValue, StorageOp } from "@/lib/protocol";
import { SHOW_PANEL_COMMAND_PREFIX, type FrameContext, type HostMethod, type RuntimeCommand } from "@/lib/extension-host-api";
import { usePreferences } from "@/features/preferences/store";
import { openLink } from "@/features/browser/open";
import { STANDALONE_KINDS, type StandaloneKind } from "@/features/workspace/panels";
import { activeThreadId, openAgent, openNewThread, openPanel } from "@/features/workspace/open";
import { askCreateBranch } from "@/features/git/dialogs";
import { useTabs } from "@/features/workspace/tabs-store";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import { runCommand } from "../contributions/commands";
import { useExtensions } from "../store";
import { toAgentSummary, toTranscript } from "./agent-summary";
import { HostCallError, type FrameBridge } from "./bridge";
import { addCodeHook, removeCodeHook, runCodeCommand, setAgentSubscription } from "./frames";
import { openExtensionPanel } from "./open-panel";
import { inScope, projectScope } from "./project-scope";
import { openUrlNeedsConsent } from "./permissions";
import { RUNTIME_COMMAND_ID, registerCommand, setStatusText, unregisterCommand } from "./store";

/** Status items are short, like the title bar's other text. */
const MAX_STATUS_CHARS = 24;
const MAX_TITLE_CHARS = 80;

/** The frame a handler serves. */
export interface FrameHandle {
  bridge: () => FrameBridge;
  context: () => FrameContext;
  /** Panels only: sets the tab title. */
  setTitle?: (title: string) => void;
}

type Params = Record<string, unknown>;

function text(params: Params, key: string): string {
  const value = params[key];
  if (typeof value !== "string") throw new HostCallError("invalid", `"${key}" must be a string`);
  return value;
}

function optionalText(params: Params, key: string): string | undefined {
  return params[key] === undefined || params[key] === null ? undefined : text(params, key);
}

function agentOf(agentId: string) {
  const agent = useAgents.getState().agents[agentId];
  if (!agent) throw new HostCallError("not_found", `There's no agent ${agentId}`);
  return agent;
}

/** The agent, when it's in a project the extension is on in; otherwise as if it didn't exist. */
async function visibleAgent(extensionId: string, agentId: string) {
  const agent = useAgents.getState().agents[agentId];
  return agent && inScope(await projectScope(extensionId), agent.info.projectId) ? agent : undefined;
}

/** Refuses an answer to a question or permission prompt of an agent the extension can't see. */
async function checkRequestScope(extensionId: string, requestId: string): Promise<void> {
  const asking = Object.values(useAgents.getState().agents).find(
    (a) => a.pendingPermission?.id === requestId || a.pendingQuestion?.id === requestId,
  );
  if (asking && !inScope(await projectScope(extensionId), asking.info.projectId)) {
    throw new HostCallError("permission_denied", "The extension is turned off in this agent's project");
  }
}

/** Opens the Create branch dialog for a thread the extension can see; the user decides. */
async function createBranch(extensionId: string, args: JsonValue): Promise<JsonValue> {
  const params = (args && typeof args === "object" && !Array.isArray(args) ? args : {}) as Params;
  const threadId = optionalText(params, "threadId") ?? activeThreadId();
  const agent = threadId ? await visibleAgent(extensionId, threadId) : undefined;
  if (!agent) throw new HostCallError("not_found", "Open a thread to make a branch from");
  const created = await askCreateBranch(agent.info.rootId, optionalText(params, "name"));
  return created ? { ...created } : null;
}

function runCoreCommand(commandId: string): void {
  if (commandId === "muon.newThread") return openNewThread();
  if (commandId === "muon.openSettings") return useTabs.getState().openSettings();
  const kind = commandId.slice(SHOW_PANEL_COMMAND_PREFIX.length);
  if (!(STANDALONE_KINDS as readonly string[]).includes(kind)) throw new HostCallError("not_found", `There's no panel "${kind}"`);
  openPanel({ kind: kind as StandaloneKind });
}

/** Runs one of the extension's own commands (qualified id) or an allowed core command. */
export async function executeExtensionCommand(extensionId: string, commandId: string, args: JsonValue = null): Promise<JsonValue> {
  if (commandId === "muon.createBranch") return createBranch(extensionId, args);
  if (!commandId.startsWith(`${extensionId}.`)) {
    runCoreCommand(commandId);
    return null;
  }
  const declared = useExtensions.getState().contributions?.commands.find((c) => c.id === commandId);
  if (declared) {
    if (declared.action.kind === "code") return runCodeCommand(extensionId, declared.action.name, args);
    await runCommand(declared);
    return null;
  }
  return runCodeCommand(extensionId, commandId.slice(extensionId.length + 1), args);
}

function runtimeCommand(params: Params): RuntimeCommand {
  const id = text(params, "id");
  if (!RUNTIME_COMMAND_ID.test(id)) throw new HostCallError("invalid", `"${id}" isn't a valid command id`);
  const when = optionalText(params, "when");
  if (when !== undefined && when !== "thread" && when !== "project") throw new HostCallError("invalid", `"when" must be "thread" or "project"`);
  return {
    id,
    title: text(params, "title").slice(0, MAX_TITLE_CHARS),
    category: optionalText(params, "category"),
    icon: optionalText(params, "icon"),
    when,
  };
}

/** Asks the user before an extension opens a link it couldn't fetch from itself, showing the whole URL. */
async function confirmOpenUrl(extensionId: string, url: string): Promise<boolean> {
  const name = useExtensions.getState().list?.extensions.find((e) => e.id === extensionId)?.displayName ?? extensionId;
  return ask(`${name} wants to open\n${url}`, { title: "Open link?", kind: "warning", okLabel: "Open", cancelLabel: "Cancel" });
}

/** The function that carries out `frame`'s checked calls. */
export function createHostHandler(frame: FrameHandle): (method: HostMethod, params: Params) => Promise<unknown> {
  const id = frame.bridge().identity.extensionId;
  const transcripts = () => frame.bridge().identity.granted.includes("transcripts:read");
  const agents = (call: Parameters<typeof api.extensionAgents>[1]) => api.extensionAgents(id, call);
  const storage = (op: StorageOp) => api.extensionStorage(id, op);

  return async (method, p) => {
    switch (method) {
      case "agents.list": {
        const projectId = optionalText(p, "projectId");
        const models = useWorkspace.getState().models;
        const scope = await projectScope(id);
        return Object.values(useAgents.getState().agents)
          .filter((a) => inScope(scope, a.info.projectId) && (!projectId || a.info.projectId === projectId))
          .map((a) => toAgentSummary(a, models, transcripts()));
      }
      case "agents.get": {
        const agent = await visibleAgent(id, text(p, "agentId"));
        return agent ? toAgentSummary(agent, useWorkspace.getState().models, transcripts()) : null;
      }
      case "agents.subscribe":
      case "agents.unsubscribe":
        setAgentSubscription(frame.bridge(), method === "agents.subscribe");
        return null;
      case "agents.transcript": {
        const agentId = text(p, "agentId");
        const agent = await visibleAgent(id, agentId);
        if (!agent) throw new HostCallError("not_found", `There's no agent ${agentId}`);
        return toTranscript(agent);
      }
      case "agents.send": {
        const mode = optionalText(p, "mode");
        if (mode !== undefined && mode !== "queue" && mode !== "steer") throw new HostCallError("invalid", `"mode" must be "queue" or "steer"`);
        return agents({ method: "send", agentId: text(p, "agentId"), text: text(p, "text"), mode });
      }
      case "agents.startThread":
        return agents({ method: "startThread", projectId: text(p, "projectId"), prompt: text(p, "prompt"), model: optionalText(p, "model") });
      case "agents.stop":
      case "agents.resume":
      case "agents.tasks":
        return agents({ method: method.slice("agents.".length) as "stop" | "resume" | "tasks", agentId: text(p, "agentId") });
      case "agents.fork":
        return agents({ method: "fork", agentId: text(p, "agentId"), turn: Number(p.turn) });
      case "agents.answerQuestion": {
        const requestId = text(p, "requestId");
        await checkRequestScope(id, requestId);
        return agents({ method: "answerQuestion", requestId, answers: (p.answers ?? null) as never });
      }
      case "agents.resolvePermission": {
        const requestId = text(p, "requestId");
        await checkRequestScope(id, requestId);
        return agents({ method: "resolvePermission", requestId, decision: p.decision as never });
      }
      case "agents.configure":
        return agents({ method: "configure", agentId: text(p, "agentId"), options: (p.options ?? {}) as never });
      case "agents.editTasks":
        return agents({ method: "editTasks", agentId: text(p, "agentId"), ops: (p.ops ?? []) as never });

      case "files.list":
        return api.extensionListFiles(id, text(p, "threadId"));
      case "files.read":
        return api.extensionReadFile(id, text(p, "threadId"), text(p, "path"));
      case "files.write":
        await api.extensionWriteFile(id, text(p, "threadId"), text(p, "path"), text(p, "text"));
        return null;
      case "shell.run":
        return api.extensionShell(id, text(p, "threadId"), text(p, "command"));

      case "ui.toast": {
        const kind = optionalText(p, "kind");
        const show = kind === "success" ? toast.success : kind === "error" ? toast.error : toast;
        show(text(p, "message"), { description: optionalText(p, "description") });
        return null;
      }
      case "ui.openPanel":
        openExtensionPanel(id, text(p, "panelId"), (p.params ?? undefined) as JsonValue | undefined);
        return null;
      case "ui.openFile": {
        const line = typeof p.line === "number" ? p.line : undefined;
        openPanel({ kind: "file", agentId: text(p, "threadId"), path: text(p, "path"), target: line ? { line } : undefined }, { keep: true });
        return null;
      }
      case "ui.openAgent": {
        const agent = agentOf(text(p, "agentId"));
        // The tasks tool's changes are tracked in the store, so the frame needn't see transcripts.
        const task = p.taskId === undefined || p.taskId === null ? undefined : agent.tasks.find((t) => t.id === p.taskId);
        openAgent(agent.info.id, { keep: true, itemKey: task?.changeKey ?? undefined });
        return null;
      }
      case "ui.openUrl": {
        const url = text(p, "url");
        if (openUrlNeedsConsent(frame.bridge().identity.granted, url) && !(await confirmOpenUrl(id, url))) {
          throw new HostCallError("permission_denied", "The user didn't open the link");
        }
        openLink(url);
        return null;
      }
      case "ui.setTitle":
        frame.setTitle?.(text(p, "title").slice(0, MAX_TITLE_CHARS));
        return null;
      case "ui.setStatus": {
        const status = optionalText(p, "text");
        setStatusText(id, text(p, "itemId"), status ? status.slice(0, MAX_STATUS_CHARS) : null);
        return null;
      }

      case "commands.execute":
        return executeExtensionCommand(id, text(p, "commandId"), (p.args ?? null) as JsonValue);
      case "commands.register":
        registerCommand(id, runtimeCommand(p));
        return null;
      case "commands.unregister":
        unregisterCommand(id, text(p, "id"));
        return null;

      case "settings.get":
        return api.extensionSetting(id, text(p, "key"));
      case "settings.set":
        await api.extensionSetSetting(id, text(p, "key"), (p.value ?? null) as JsonValue);
        void usePreferences.getState().reload();
        return null;

      case "storage.get":
        return storage({ op: "get", key: text(p, "key") });
      case "storage.set":
        return storage({ op: "set", key: text(p, "key"), value: (p.value ?? null) as JsonValue });
      case "storage.delete":
        return storage({ op: "delete", key: text(p, "key") });
      case "storage.keys":
        return storage({ op: "keys" });

      case "net.fetch":
        return api.extensionFetch(id, {
          url: text(p, "url"),
          method: optionalText(p, "method"),
          headers: (p.headers ?? {}) as Record<string, string>,
          body: optionalText(p, "body"),
        });
      case "clipboard.writeText":
        await navigator.clipboard.writeText(text(p, "text"));
        return null;

      case "hooks.on":
        return { registrationId: await addCodeHook(id, text(p, "event") as HookEvent, optionalText(p, "matcher") ?? null) };
      case "hooks.off":
        await removeCodeHook(id, text(p, "registrationId"));
        return null;
    }
  };
}
