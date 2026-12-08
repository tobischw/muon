import { beforeEach, describe, expect, it, vi } from "vitest";
import type { CommandContribution } from "@/lib/protocol";
import type { HostMethod } from "@/lib/extension-host-api";

const api = vi.hoisted(() => ({
  extensionAgents: vi.fn(async (_id: string, _call: unknown) => "agents-result"),
  extensionProjects: vi.fn(async (_id: string) => ["p", "q"]),
  extensionStorage: vi.fn(async (_id: string, _op: unknown) => "storage-result"),
  extensionListFiles: vi.fn(),
  extensionReadFile: vi.fn(),
  extensionWriteFile: vi.fn(),
  extensionShell: vi.fn(),
  extensionSetting: vi.fn(),
  extensionSetSetting: vi.fn(),
  extensionFetch: vi.fn(),
}));
const toast = vi.hoisted(() => Object.assign(vi.fn(), { success: vi.fn(), error: vi.fn() }));
const m = vi.hoisted(() => ({
  openLink: vi.fn(),
  ask: vi.fn(async () => true),
  openAgent: vi.fn(),
  openNewThread: vi.fn(),
  openPanel: vi.fn(),
  openSettings: vi.fn(),
  reload: vi.fn(async () => {}),
  runCommand: vi.fn(async () => {}),
  runCodeCommand: vi.fn(async () => "code-result"),
  addCodeHook: vi.fn(async () => "hook-1"),
  removeCodeHook: vi.fn(async () => {}),
  setAgentSubscription: vi.fn(),
  openExtensionPanel: vi.fn(),
  sendNative: vi.fn(async () => {}),
  askMergeThread: vi.fn(async () => true),
  setThreadMark: vi.fn(),
  notificationsOn: true,
  agents: {} as Record<string, unknown>,
  commands: [] as CommandContribution[],
}));
vi.mock("@/lib/api", () => ({ api }));
vi.mock("sonner", () => ({ toast }));
// Links follow the `links.openIn` setting there (features/browser/open).
vi.mock("@/features/browser/open", () => ({ openLink: m.openLink }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ ask: m.ask }));
vi.mock("@/features/preferences/store", () => ({
  usePreferences: { getState: () => ({ reload: m.reload }) },
  nativeNotificationsEnabled: () => m.notificationsOn,
}));
vi.mock("@/features/agents/notifications", () => ({ sendNative: m.sendNative }));
vi.mock("@/features/merging/merge-dialog", () => ({ askMergeThread: m.askMergeThread }));
vi.mock("./marks-store", () => ({ setThreadMark: m.setThreadMark }));
vi.mock("@/features/workspace/open", () => ({ openAgent: m.openAgent, openNewThread: m.openNewThread, openPanel: m.openPanel }));
vi.mock("@/features/workspace/tabs-store", () => ({ useTabs: { getState: () => ({ openSettings: m.openSettings }) } }));
vi.mock("@/store/agents-store", () => ({ useAgents: { getState: () => ({ agents: m.agents }) } }));
vi.mock("@/store/workspace", () => ({ useWorkspace: { getState: () => ({ models: [] }) } }));
vi.mock("../contributions/commands", () => ({ runCommand: m.runCommand }));
vi.mock("../store", () => ({
  useExtensions: { getState: () => ({ contributions: { commands: m.commands }, list: { extensions: [{ id: EXT_ID, displayName: "Meter" }] } }) },
}));
vi.mock("./agent-summary", () => ({
  toAgentSummary: (a: { info: { id: string } }, _models: unknown, transcripts: boolean) => ({ id: a.info.id, ...(transcripts && { transcripts }) }),
  toTranscript: (a: { info: { id: string } }) => [`transcript of ${a.info.id}`],
}));
vi.mock("./frames", () => ({
  addCodeHook: m.addCodeHook,
  removeCodeHook: m.removeCodeHook,
  runCodeCommand: m.runCodeCommand,
  setAgentSubscription: m.setAgentSubscription,
}));
vi.mock("./open-panel", () => ({ openExtensionPanel: m.openExtensionPanel }));

const EXT_ID = "acme.meter";
const { createHostHandler, executeExtensionCommand } = await import("./backend");
const { useHostDialogs } = await import("./dialogs");
const { HostCallError } = await import("./bridge");
const { useExtensionHost } = await import("./store");
const { forgetProjectScopes } = await import("./project-scope");

const EXT = "acme.meter";
const bridge = { identity: { extensionId: EXT, granted: ["network:https://api.acme.dev"] } };
const setTitle = vi.fn();
const handler = createHostHandler({ bridge: () => bridge as never, context: () => ({}) as never, setTitle });
const call = (method: HostMethod, params: Record<string, unknown> = {}) => handler(method, params);

const agent = (id: string, projectId: string) => ({ info: { id, projectId } });
const declared = (id: string, action: CommandContribution["action"]) => ({ id, extensionId: EXT, title: id, category: "", icon: null, action }) as CommandContribution;

beforeEach(() => {
  vi.clearAllMocks();
  m.agents = { a: agent("a", "p"), b: agent("b", "q") };
  m.commands = [];
  api.extensionProjects.mockImplementation(async () => ["p", "q"]);
  forgetProjectScopes();
  useExtensionHost.setState({ statusTexts: {}, badges: {}, commands: [], startedMains: {} });
});

describe("executeExtensionCommand", () => {
  it("runs the core commands an extension may use", async () => {
    expect(await executeExtensionCommand(EXT, "muon.newThread")).toBeNull();
    expect(m.openNewThread).toHaveBeenCalledOnce();
    await executeExtensionCommand(EXT, "muon.openSettings");
    expect(m.openSettings).toHaveBeenCalledOnce();
    await executeExtensionCommand(EXT, "muon.showPanel:sourceControl");
    expect(m.openPanel).toHaveBeenCalledWith({ kind: "sourceControl" });
  });

  it("refuses to show a panel that isn't standalone", async () => {
    for (const kind of ["agent", "file", "nope", ""]) {
      await expect(executeExtensionCommand(EXT, `muon.showPanel:${kind}`)).rejects.toMatchObject({ code: "not_found" });
    }
    expect(m.openPanel).not.toHaveBeenCalled();
  });

  it("runs a declared code command by its action's name, in the background page", async () => {
    m.commands = [declared(`${EXT}.refresh`, { kind: "code", name: "doRefresh" } as never)];
    expect(await executeExtensionCommand(EXT, `${EXT}.refresh`, { force: true })).toBe("code-result");
    expect(m.runCodeCommand).toHaveBeenCalledWith(EXT, "doRefresh", { force: true });
  });

  it("runs other declared commands as contributions", async () => {
    const shell = declared(`${EXT}.build`, { kind: "shell", command: "make" } as never);
    m.commands = [shell];
    expect(await executeExtensionCommand(EXT, `${EXT}.build`)).toBeNull();
    expect(m.runCommand).toHaveBeenCalledWith(shell);
    expect(m.runCodeCommand).not.toHaveBeenCalled();
  });

  it("runs an undeclared own command as a registered one, by its local id", async () => {
    await executeExtensionCommand(EXT, `${EXT}.later.added`);
    expect(m.runCodeCommand).toHaveBeenCalledWith(EXT, "later.added", null);
  });

  it("doesn't take another extension's declared command as its own", async () => {
    m.commands = [declared("acme.meterx.run", { kind: "shell", command: "x" } as never)];
    await expect(executeExtensionCommand(EXT, "acme.meterx.run")).rejects.toBeInstanceOf(HostCallError);
    expect(m.runCommand).not.toHaveBeenCalled();
  });
});

describe("createHostHandler", () => {
  describe("agents", () => {
    it("lists agents, optionally of one project", async () => {
      expect(await call("agents.list")).toEqual([{ id: "a" }, { id: "b" }]);
      expect(await call("agents.list", { projectId: "q" })).toEqual([{ id: "b" }]);
      expect(await call("agents.list", { projectId: null })).toEqual([{ id: "a" }, { id: "b" }]);
    });

    it("gets one agent, or null; a transcript needs the agent to exist", async () => {
      expect(await call("agents.get", { agentId: "a" })).toEqual({ id: "a" });
      expect(await call("agents.get", { agentId: "zzz" })).toBeNull();
      expect(await call("agents.transcript", { agentId: "a" })).toEqual(["transcript of a"]);
      await expect(call("agents.transcript", { agentId: "zzz" })).rejects.toMatchObject({ code: "not_found" });
    });

    it("hides the agents of projects the extension is turned off in", async () => {
      api.extensionProjects.mockImplementation(async () => ["q"]);
      forgetProjectScopes();
      m.agents = { a: { ...agent("a", "p"), pendingQuestion: { id: "question-1" } }, b: agent("b", "q") };
      expect(await call("agents.list")).toEqual([{ id: "b" }]);
      expect(await call("agents.list", { projectId: "p" })).toEqual([]);
      expect(await call("agents.get", { agentId: "a" })).toBeNull();
      await expect(call("agents.transcript", { agentId: "a" })).rejects.toMatchObject({ code: "not_found" });
      await expect(call("agents.answerQuestion", { requestId: "question-1", answers: null })).rejects.toMatchObject({
        code: "permission_denied",
      });
      expect(api.extensionAgents).not.toHaveBeenCalled();
      expect(await call("agents.transcript", { agentId: "b" })).toEqual(["transcript of b"]);
    });

    it("subscribes this frame's bridge", async () => {
      await call("agents.subscribe");
      await call("agents.unsubscribe");
      expect(m.setAgentSubscription.mock.calls).toEqual([
        [bridge, true],
        [bridge, false],
      ]);
    });

    it("checks param types before calling the engine", async () => {
      await expect(call("agents.get", { agentId: 1 })).rejects.toMatchObject({ code: "invalid", message: `"agentId" must be a string` });
      await expect(call("agents.send", { agentId: "a" })).rejects.toMatchObject({ code: "invalid", message: `"text" must be a string` });
      await expect(call("agents.send", { agentId: "a", text: "hi", mode: "now" })).rejects.toMatchObject({ code: "invalid" });
      await expect(call("agents.startThread", { projectId: "p", prompt: "x", model: 5 })).rejects.toMatchObject({ code: "invalid" });
      expect(api.extensionAgents).not.toHaveBeenCalled();
    });

    it("sends control calls to the engine as this extension", async () => {
      expect(await call("agents.send", { agentId: "a", text: "hi", mode: "steer" })).toBe("agents-result");
      await call("agents.send", { agentId: "a", text: "hi", mode: null });
      await call("agents.stop", { agentId: "a" });
      await call("agents.tasks", { agentId: "a" });
      await call("agents.fork", { agentId: "a", turn: "3" });
      await call("agents.startThread", { projectId: "p", prompt: "go" });
      expect(api.extensionAgents.mock.calls).toEqual([
        [EXT, { method: "send", agentId: "a", text: "hi", mode: "steer" }],
        [EXT, { method: "send", agentId: "a", text: "hi", mode: undefined }],
        [EXT, { method: "stop", agentId: "a" }],
        [EXT, { method: "tasks", agentId: "a" }],
        [EXT, { method: "fork", agentId: "a", turn: 3 }],
        [EXT, { method: "startThread", projectId: "p", prompt: "go", model: undefined }],
      ]);
    });

    it("says what a waiting agent asks only with transcripts:read", async () => {
      expect(await call("agents.get", { agentId: "a" })).toEqual({ id: "a" });
      bridge.identity.granted.push("transcripts:read");
      try {
        expect(await call("agents.get", { agentId: "a" })).toEqual({ id: "a", transcripts: true });
        expect(await call("agents.list", { projectId: "p" })).toEqual([{ id: "a", transcripts: true }]);
      } finally {
        bridge.identity.granted.pop();
      }
    });

    it("answers what a visible agent waits for, by its request id", async () => {
      m.agents = { a: { ...agent("a", "p"), pendingPermission: { id: "perm-1" }, pendingQuestion: { id: "ask-1" } } };
      const answers = [{ question: "Which database?", selected: ["Postgres"], other: null }];
      await call("agents.resolvePermission", { requestId: "perm-1", decision: "allowOnce" });
      await call("agents.answerQuestion", { requestId: "ask-1", answers });
      expect(api.extensionAgents.mock.calls).toEqual([
        [EXT, { method: "resolvePermission", requestId: "perm-1", decision: "allowOnce" }],
        [EXT, { method: "answerQuestion", requestId: "ask-1", answers }],
      ]);
    });

    it("organizes threads through the engine", async () => {
      await call("agents.rename", { agentId: "a", title: "Review" });
      await call("agents.archive", { agentId: "a", archived: true });
      await call("agents.moveToFolder", { agentId: "a", folder: ["Reviews", "Old"] });
      await call("agents.moveToFolder", { agentId: "a", folder: null });
      await call("agents.pin", { agentId: "a", pinned: false });
      expect(api.extensionAgents.mock.calls.map(([, c]) => c)).toEqual([
        { method: "rename", agentId: "a", title: "Review" },
        { method: "archive", agentId: "a", archived: true },
        { method: "moveToFolder", agentId: "a", folder: ["Reviews", "Old"] },
        { method: "moveToFolder", agentId: "a", folder: null },
        { method: "pin", agentId: "a", pinned: false },
      ]);
    });

    it("refuses organizing calls with bad params", async () => {
      await expect(call("agents.archive", { agentId: "a", archived: "yes" })).rejects.toMatchObject({ code: "invalid" });
      await expect(call("agents.moveToFolder", { agentId: "a", folder: "Reviews" })).rejects.toMatchObject({ code: "invalid" });
      await expect(call("agents.moveToFolder", { agentId: "a", folder: ["", "x"] })).rejects.toMatchObject({ code: "invalid" });
      expect(api.extensionAgents).not.toHaveBeenCalled();
    });

    it("starts a thread from a branch, in a folder, in Ask or Auto-edit", async () => {
      await call("agents.startThread", { projectId: "p", prompt: "Review", base: "feature", folder: ["Reviews"], mode: "autoEdit" });
      expect(api.extensionAgents).toHaveBeenCalledWith(EXT, {
        method: "startThread",
        projectId: "p",
        prompt: "Review",
        model: undefined,
        base: "feature",
        folder: ["Reviews"],
        mode: "autoEdit",
      });
      await expect(call("agents.startThread", { projectId: "p", prompt: "x", mode: "yolo" })).rejects.toMatchObject({ code: "invalid" });
    });

    it("fills in empty options and ops", async () => {
      await call("agents.configure", { agentId: "a" });
      await call("agents.editTasks", { agentId: "a" });
      await call("agents.answerQuestion", { requestId: "r" });
      expect(api.extensionAgents.mock.calls.map(([, c]) => c)).toEqual([
        { method: "configure", agentId: "a", options: {} },
        { method: "editTasks", agentId: "a", ops: [] },
        { method: "answerQuestion", requestId: "r", answers: null },
      ]);
    });
  });

  describe("ui", () => {
    it("toasts by kind", async () => {
      await call("ui.toast", { message: "Saved", kind: "success" });
      await call("ui.toast", { message: "Broke", kind: "error", description: "why" });
      await call("ui.toast", { message: "Note", kind: "weird" });
      expect(toast.success).toHaveBeenCalledWith("Saved", { description: undefined });
      expect(toast.error).toHaveBeenCalledWith("Broke", { description: "why" });
      expect(toast).toHaveBeenCalledWith("Note", { description: undefined });
    });

    it("opens a thread's file kept, at a line when given one", async () => {
      await call("ui.openFile", { threadId: "a", path: "src/x.ts", line: 7 });
      await call("ui.openFile", { threadId: "a", path: "src/x.ts", line: "7" });
      expect(m.openPanel.mock.calls).toEqual([
        [{ kind: "file", agentId: "a", path: "src/x.ts", target: { line: 7 } }, { keep: true }],
        [{ kind: "file", agentId: "a", path: "src/x.ts", target: undefined }, { keep: true }],
      ]);
    });

    it("opens an agent, at the item where a task last changed", async () => {
      m.agents.a = { info: { id: "a", projectId: "p" }, tasks: [{ id: 2, changeKey: "item-9" }, { id: 3, changeKey: null }] };
      await call("ui.openAgent", { agentId: "a", taskId: 2 });
      await call("ui.openAgent", { agentId: "a", taskId: 3 });
      await call("ui.openAgent", { agentId: "a" });
      expect(m.openAgent.mock.calls).toEqual([
        ["a", { keep: true, itemKey: "item-9" }],
        ["a", { keep: true, itemKey: undefined }],
        ["a", { keep: true, itemKey: undefined }],
      ]);
      await expect(call("ui.openAgent", { agentId: "gone" })).rejects.toMatchObject({ code: "not_found" });
    });

    it("opens its panels with their params", async () => {
      await call("ui.openPanel", { panelId: "spend", params: { range: 7 } });
      await call("ui.openPanel", { panelId: "spend", params: null });
      expect(m.openExtensionPanel.mock.calls).toEqual([
        [EXT, "spend", { range: 7 }],
        [EXT, "spend", undefined],
      ]);
    });

    it("caps panel titles and status text", async () => {
      await call("ui.setTitle", { title: "t".repeat(200) });
      expect(setTitle).toHaveBeenCalledWith("t".repeat(80));
      await call("ui.setStatus", { itemId: "cost", text: "$".repeat(50) });
      expect(useExtensionHost.getState().statusTexts).toEqual({ [`${EXT}/cost`]: "$".repeat(24) });
    });

    it("hides a status item given no text", async () => {
      await call("ui.setStatus", { itemId: "cost", text: "$1" });
      await call("ui.setStatus", { itemId: "cost", text: "" });
      expect(useExtensionHost.getState().statusTexts).toEqual({});
      await call("ui.setStatus", { itemId: "cost", text: "$1" });
      await call("ui.setStatus", { itemId: "cost" });
      expect(useExtensionHost.getState().statusTexts).toEqual({});
    });

    it("gives a toast buttons that run commands when clicked", async () => {
      m.commands = [declared(`${EXT}.open`, { kind: "code", name: "open" } as never)];
      await call("ui.toast", { message: "Ready", actions: [{ label: "Open", command: `${EXT}.open`, args: { id: 1 } }, { label: "New thread", command: "muon.newThread" }] });
      const [, options] = toast.mock.calls[0] as [string, { action: { label: string; onClick: () => void }; cancel: { label: string; onClick: () => void } }];
      expect([options.action.label, options.cancel.label]).toEqual(["Open", "New thread"]);
      expect(m.runCodeCommand).not.toHaveBeenCalled();
      options.action.onClick();
      options.cancel.onClick();
      await vi.waitFor(() => expect(m.runCodeCommand).toHaveBeenCalledWith(EXT, "open", { id: 1 }));
      expect(m.openNewThread).toHaveBeenCalledOnce();
    });

    it("sends system notifications only while Muon isn't in front, naming the extension, a few a minute", async () => {
      let focused = true;
      vi.stubGlobal("document", { hasFocus: () => focused });
      try {
        expect(await call("ui.notify", { title: "Needs approval" })).toBe(false);
        focused = false;
        m.notificationsOn = false;
        expect(await call("ui.notify", { title: "Needs approval" })).toBe(false);
        m.notificationsOn = true;
        expect(m.sendNative).not.toHaveBeenCalled();
        for (let i = 0; i < 3; i++) expect(await call("ui.notify", { title: "Needs approval", body: "Run tests" })).toBe(true);
        expect(m.sendNative).toHaveBeenCalledWith("Meter: Needs approval", "Run tests");
        await expect(call("ui.notify", { title: "Again" })).rejects.toMatchObject({ code: "rate_limited" });
      } finally {
        vi.unstubAllGlobals();
      }
    });

    it("marks threads it can see, and badges its panels", async () => {
      await call("ui.setThreadMark", { agentId: "a", markId: "prOpen", on: true });
      expect(m.setThreadMark).toHaveBeenCalledWith(EXT, "prOpen", "a", true);
      await expect(call("ui.setThreadMark", { agentId: "zzz", markId: "prOpen", on: true })).rejects.toMatchObject({ code: "not_found" });
      await call("ui.setBadge", { panelId: "spend", count: 3.7 });
      expect(useExtensionHost.getState().badges).toEqual({ [`${EXT}/spend`]: 3 });
      await call("ui.setBadge", { panelId: "spend", count: 0 });
      expect(useExtensionHost.getState().badges).toEqual({});
      await expect(call("ui.setBadge", { panelId: "spend", count: "2" })).rejects.toMatchObject({ code: "invalid" });
    });

    it("asks the user in Muon's dialogs, one at a time per extension, naming it", async () => {
      useHostDialogs.setState({ queue: [] });
      const picked = call("ui.pick", { title: "Which environment?", items: [{ label: "Staging", value: "stg" }, { label: "Production" }] });
      await vi.waitFor(() => expect(useHostDialogs.getState().queue).toHaveLength(1));
      const [dialog] = useHostDialogs.getState().queue;
      expect(dialog).toMatchObject({ extensionId: EXT, from: "Meter", request: { kind: "pick", title: "Which environment?" } });
      await expect(call("ui.confirm", { title: "Deploy?" })).rejects.toMatchObject({ code: "invalid" });
      dialog.answer("stg");
      await expect(picked).resolves.toBe("stg");

      const typed = call("ui.input", { title: "Branch name", value: "feature/x" });
      await vi.waitFor(() => expect(useHostDialogs.getState().queue).toHaveLength(1));
      expect(useHostDialogs.getState().queue[0].request).toMatchObject({ kind: "input", value: "feature/x" });
      useHostDialogs.getState().queue[0].answer(null);
      await expect(typed).resolves.toBeNull();
      await expect(call("ui.pick", { title: "Nothing", items: [] })).rejects.toMatchObject({ code: "invalid" });
    });

    it("ignores a title from a frame that has no tab", async () => {
      const main = createHostHandler({ bridge: () => bridge as never, context: () => ({}) as never });
      await expect(main("ui.setTitle", { title: "x" })).resolves.toBeNull();
    });
  });

  describe("commands", () => {
    it("registers a runtime command under the extension, capping its title", async () => {
      await call("commands.register", { id: "sync", title: "S".repeat(100), when: "thread", category: null });
      expect(useExtensionHost.getState().commands).toEqual([
        { id: "sync", title: "S".repeat(80), category: undefined, icon: undefined, when: "thread", extensionId: EXT, qualifiedId: `${EXT}.sync` },
      ]);
      await call("commands.unregister", { id: "sync" });
      expect(useExtensionHost.getState().commands).toEqual([]);
    });

    it("refuses bad ids and conditions", async () => {
      for (const id of ["", ".hidden", "has space", "a/b", "x".repeat(65)]) {
        await expect(call("commands.register", { id, title: "X" }), id).rejects.toMatchObject({ code: "invalid" });
      }
      await expect(call("commands.register", { id: "ok", title: "X", when: "always" })).rejects.toMatchObject({ code: "invalid" });
      expect(useExtensionHost.getState().commands).toEqual([]);
    });

    it("opens the merge confirmation for a thread the extension sees", async () => {
      m.agents = { a: { info: { id: "a", rootId: "a", projectId: "p" } } };
      expect(await executeExtensionCommand(EXT, "muon.mergeThread", { threadId: "a" })).toBe(true);
      expect(m.askMergeThread).toHaveBeenCalledWith("a");
      await expect(executeExtensionCommand(EXT, "muon.mergeThread", { threadId: "zzz" })).rejects.toMatchObject({ code: "not_found" });
    });

    it("executes with the args it was given", async () => {
      await call("commands.execute", { commandId: `${EXT}.go`, args: [1] });
      expect(m.runCodeCommand).toHaveBeenCalledWith(EXT, "go", [1]);
    });
  });

  describe("settings, storage, network and hooks", () => {
    it("reloads preferences after setting one", async () => {
      await call("settings.set", { key: "meter.budget", value: 5 });
      await call("settings.set", { key: "meter.budget" });
      expect(api.extensionSetSetting.mock.calls).toEqual([
        [EXT, "meter.budget", 5],
        [EXT, "meter.budget", null],
      ]);
      expect(m.reload).toHaveBeenCalledTimes(2);
    });

    it("maps storage calls to engine ops", async () => {
      await call("storage.get", { key: "k" });
      await call("storage.set", { key: "k" });
      await call("storage.delete", { key: "k" });
      await call("storage.keys");
      expect(api.extensionStorage.mock.calls).toEqual([
        [EXT, { op: "get", key: "k" }],
        [EXT, { op: "set", key: "k", value: null }],
        [EXT, { op: "delete", key: "k" }],
        [EXT, { op: "keys" }],
      ]);
    });

    it("fetches with empty headers by default", async () => {
      await call("net.fetch", { url: "https://api.acme.dev" });
      expect(api.extensionFetch).toHaveBeenCalledWith(EXT, { url: "https://api.acme.dev", method: undefined, headers: {}, body: undefined });
    });

    it("registers hooks with a null matcher by default", async () => {
      expect(await call("hooks.on", { event: "Stop" })).toEqual({ registrationId: "hook-1" });
      expect(m.addCodeHook).toHaveBeenCalledWith(EXT, "Stop", null);
      await call("hooks.off", { registrationId: "hook-1" });
      expect(m.removeCodeHook).toHaveBeenCalledWith(EXT, "hook-1");
    });

    it("asks before opening a link the extension can't fetch from, and not otherwise", async () => {
      await call("ui.openUrl", { url: "https://api.acme.dev/docs" });
      expect(m.ask).not.toHaveBeenCalled();
      expect(m.openLink).toHaveBeenCalledWith("https://api.acme.dev/docs");

      m.ask.mockResolvedValueOnce(false);
      await expect(call("ui.openUrl", { url: "https://evil.dev/?d=1" })).rejects.toMatchObject({ code: "permission_denied" });
      expect(m.ask).toHaveBeenCalledWith(expect.stringContaining("https://evil.dev/?d=1"), expect.objectContaining({ title: "Open link?" }));
      expect(m.openLink).not.toHaveBeenCalledWith("https://evil.dev/?d=1");
    });

    it("opens URLs and writes the clipboard", async () => {
      const writeText = vi.fn(async () => {});
      vi.stubGlobal("navigator", { clipboard: { writeText } });
      await call("ui.openUrl", { url: "https://acme.dev" });
      expect(m.ask).toHaveBeenCalled();
      await call("clipboard.writeText", { text: "copied" });
      expect(m.openLink).toHaveBeenCalledWith("https://acme.dev");
      expect(writeText).toHaveBeenCalledWith("copied");
      vi.unstubAllGlobals();
    });
  });
});
