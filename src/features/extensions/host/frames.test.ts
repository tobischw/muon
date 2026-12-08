// The frame registry's own logic: code hooks, starting and waiting for `main` pages, and what
// gets forwarded to which frame. Tauri, the stores it reads and the theme observer are faked.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { EngineEvent, Envelope } from "@/lib/protocol";
import { HOST_LIMITS } from "@/lib/extension-host-api";
import type { FrameBridge } from "./bridge";

const api = vi.hoisted(() => ({ extensionSetCodeHooks: vi.fn(async () => {}), extensionHookResult: vi.fn(async () => {}) }));
const toast = vi.hoisted(() => ({ error: vi.fn() }));
const m = vi.hoisted(() => ({
  onAgent: null as ((env: Envelope) => void) | null,
  onEngine: null as ((event: EngineEvent) => void) | null,
  onTheme: null as ((theme: unknown) => void) | null,
  onPrefs: null as ((state: unknown, previous: unknown) => void) | null,
  agents: {} as Record<string, unknown>,
  onProjects: null as ((state: unknown, previous: unknown) => void) | null,
  /** Projects each extension is on in; every frame sees project "p" unless a test says otherwise. */
  scopes: {} as Record<string, ReadonlySet<string>>,
  forgetScopes: vi.fn(),
}));
vi.mock("@/lib/api", () => ({
  api,
  onAgentEvent: async (handler: (env: Envelope) => void) => ((m.onAgent = handler), () => (m.onAgent = null)),
  onEngineEvent: async (handler: (event: EngineEvent) => void) => ((m.onEngine = handler), () => (m.onEngine = null)),
}));
vi.mock("sonner", () => ({ toast }));
vi.mock("./theme", () => ({ followTheme: (fn: (theme: unknown) => void) => ((m.onTheme = fn), () => (m.onTheme = null)) }));
vi.mock("@/features/preferences/store", () => ({
  usePreferences: { subscribe: (fn: (state: unknown, previous: unknown) => void) => ((m.onPrefs = fn), () => (m.onPrefs = null)) },
}));
vi.mock("@/store/agents-store", () => ({ useAgents: { getState: () => ({ agents: m.agents }) } }));
vi.mock("@/store/workspace", () => ({
  useWorkspace: {
    getState: () => ({ models: [] }),
    subscribe: (fn: (state: unknown, previous: unknown) => void) => ((m.onProjects = fn), () => (m.onProjects = null)),
  },
}));
vi.mock("./project-scope", () => ({
  inScope: (scope: ReadonlySet<string> | undefined, project: string) => scope?.has(project) ?? false,
  knownProjectScope: (id: string) => m.scopes[id] ?? new Set(["p"]),
  forgetProjectScopes: m.forgetScopes,
}));
vi.mock("./agent-summary", () => ({
  // Text needs transcripts:read; everything else goes to every subscriber.
  toEventsLite: (event: { type: string }, _agent: unknown, _models: unknown, transcripts: boolean) =>
    event.type === "text" && !transcripts ? [] : [{ type: event.type }],
  toProjectEventLite: (event: { type: string; projectId?: string | null }) =>
    event.type === "memoryChanged" || event.type === "skillsChanged" ? { type: event.type, projectId: event.projectId ?? null } : null,
}));

const frames = await import("./frames");
const { useExtensionHost } = await import("./store");

interface Fake {
  bridge: FrameBridge;
  call: ReturnType<typeof vi.fn>;
  emit: ReturnType<typeof vi.fn>;
}

function fakeFrame(extensionId: string, surface: "main" | "panel" = "main", granted: string[] = [], ownSettings: string[] = []): Fake {
  const call = vi.fn(async () => null as unknown);
  const emit = vi.fn();
  const bridge = { identity: { extensionId, surface, granted, ownSettings, ownPanels: [], ownStatusItems: [], ownThreadMarks: [], version: "1" }, call, emit };
  return { bridge: bridge as unknown as FrameBridge, call, emit };
}

/** Frames added in a test, removed after it so the registry starts empty. */
const added: (() => void)[] = [];
const add = (frame: Fake) => {
  const remove = frames.addFrame(frame.bridge);
  added.push(remove);
  return remove;
};

beforeEach(() => {
  vi.clearAllMocks();
  m.agents = {};
  m.scopes = {};
  useExtensionHost.setState({ statusTexts: {}, badges: {}, commands: [], startedMains: {} });
});

afterEach(() => {
  added.splice(0).forEach((remove) => remove());
  vi.useRealTimers();
});

describe("code hooks", () => {
  it("keeps each extension's registrations and sends the full list every time", async () => {
    const first = await frames.addCodeHook("h.one", "PreToolUse", "bash");
    const second = await frames.addCodeHook("h.one", "Stop", null);
    await frames.addCodeHook("h.two", "Stop", null);
    expect(first).not.toBe(second);
    expect(api.extensionSetCodeHooks).toHaveBeenNthCalledWith(2, "h.one", [
      { id: first, event: "PreToolUse", matcher: "bash" },
      { id: second, event: "Stop", matcher: null },
    ]);

    await frames.removeCodeHook("h.one", first);
    expect(api.extensionSetCodeHooks).toHaveBeenLastCalledWith("h.one", [{ id: second, event: "Stop", matcher: null }]);
    await frames.removeCodeHook("h.one", "unknown");
    expect(api.extensionSetCodeHooks).toHaveBeenLastCalledWith("h.one", [{ id: second, event: "Stop", matcher: null }]);
  });

  it("clears an extension's hooks without touching another's", async () => {
    await frames.addCodeHook("c.one", "Stop", null);
    const other = await frames.addCodeHook("c.two", "Stop", null);
    await frames.clearCodeHooks("c.one");
    expect(api.extensionSetCodeHooks).toHaveBeenLastCalledWith("c.one", []);
    const next = await frames.addCodeHook("c.two", "PreToolUse", null);
    expect(api.extensionSetCodeHooks).toHaveBeenLastCalledWith("c.two", [
      { id: other, event: "Stop", matcher: null },
      { id: next, event: "PreToolUse", matcher: null },
    ]);
  });

  it("reports a failed registration but not a failed clear", async () => {
    api.extensionSetCodeHooks.mockRejectedValueOnce(new Error("Permission denied"));
    await expect(frames.addCodeHook("f.one", "Stop", null)).rejects.toThrow("Permission denied");
    api.extensionSetCodeHooks.mockRejectedValueOnce(new Error("unknown extension"));
    await expect(frames.clearCodeHooks("f.one")).resolves.toBeUndefined();
  });
});

describe("main pages", () => {
  it("runs a command in the extension's ready main page", async () => {
    const main = fakeFrame("r.ready");
    main.call.mockResolvedValueOnce({ ok: true });
    add(main);
    expect(await frames.runCodeCommand("r.ready", "sync", [1])).toEqual({ ok: true });
    expect(main.call).toHaveBeenCalledWith("command", { name: "sync", args: [1] }, 60_000);
  });

  it("starts a lazy main page and waits for it", async () => {
    const result = frames.runCodeCommand("r.lazy", "sync");
    expect(useExtensionHost.getState().startedMains).toEqual({ "r.lazy": true });
    const main = fakeFrame("r.lazy");
    main.call.mockResolvedValueOnce("done");
    add(main);
    expect(await result).toBe("done");
    expect(main.call).toHaveBeenCalledWith("command", { name: "sync", args: null }, 60_000);
  });

  it("isn't woken by panels of the same extension", async () => {
    vi.useFakeTimers();
    const result = frames.runCodeCommand("r.panel", "sync");
    const outcome = result.then(
      () => "resolved",
      (err: Error) => err.message,
    );
    add(fakeFrame("r.panel", "panel"));
    await vi.advanceTimersByTimeAsync(HOST_LIMITS.initTimeoutMs + 2_000);
    expect(await outcome).toBe("Its background page didn't start");
  });

  it("gives up when the main page doesn't start in time, and isn't resolved later", async () => {
    vi.useFakeTimers();
    const result = frames.runCodeCommand("r.slow", "sync").catch((err: Error) => err.message);
    await vi.advanceTimersByTimeAsync(HOST_LIMITS.initTimeoutMs + 1_999);
    const late = fakeFrame("r.slow");
    await vi.advanceTimersByTimeAsync(1);
    expect(await result).toBe("Its background page didn't start");
    add(late);
    expect(late.call).not.toHaveBeenCalled();
  });

  it("forgets the extension's commands, status and hooks when its main page goes", async () => {
    const remove = add(fakeFrame("g.one"));
    useExtensionHost.setState({ statusTexts: { "g.one/cost": "$1", "g.two/x": "y" } });
    api.extensionSetCodeHooks.mockClear();
    remove();
    expect(useExtensionHost.getState().statusTexts).toEqual({ "g.two/x": "y" });
    expect(api.extensionSetCodeHooks).toHaveBeenCalledWith("g.one", []);
  });

  it("doesn't forget anything when a replaced main page goes", () => {
    const removeOld = add(fakeFrame("g.re"));
    add(fakeFrame("g.re"));
    useExtensionHost.setState({ statusTexts: { "g.re/cost": "$1" } });
    removeOld();
    expect(useExtensionHost.getState().statusTexts).toEqual({ "g.re/cost": "$1" });
    expect(api.extensionSetCodeHooks).not.toHaveBeenCalled();
  });

  it("toasts a failed runtime command instead of throwing", async () => {
    const main = fakeFrame("t.fail");
    main.call.mockRejectedValueOnce(new Error("handler threw"));
    add(main);
    await frames.runRuntimeCommand({ id: "x", title: "Sync now", extensionId: "t.fail", qualifiedId: "t.fail.x" });
    expect(toast.error).toHaveBeenCalledWith("Sync now failed", { description: "handler threw" });
  });
});

describe("followHostEvents", () => {
  let stop: () => void;
  beforeEach(async () => {
    stop = await frames.followHostEvents();
  });
  afterEach(() => stop());

  const envelope = (agentId: string, type: string) => ({ seq: 1, agentId, at: 0, event: { type } }) as unknown as Envelope;
  const tick = () => new Promise((resolve) => setTimeout(resolve, 0));

  it("sends theme changes to every frame", () => {
    const a = fakeFrame("e.a", "panel");
    const b = fakeFrame("e.b", "main");
    add(a);
    add(b);
    m.onTheme!({ dark: true });
    expect(a.emit).toHaveBeenCalledWith("theme", { dark: true });
    expect(b.emit).toHaveBeenCalledWith("theme", { dark: true });
  });

  it("sends agent events only to subscribers, and text only with transcripts:read", async () => {
    m.agents = { a1: { info: { projectId: "p" } } };
    const plain = fakeFrame("e.plain", "panel", ["agents:read"]);
    const reader = fakeFrame("e.reader", "panel", ["agents:read", "transcripts:read"]);
    const quiet = fakeFrame("e.quiet", "panel", ["agents:read"]);
    [plain, reader, quiet].forEach(add);
    frames.setAgentSubscription(plain.bridge, true);
    frames.setAgentSubscription(reader.bridge, true);

    m.onAgent!(envelope("a1", "status"));
    m.onAgent!(envelope("a1", "text"));
    m.onAgent!(envelope("gone", "status"));
    await tick();

    expect(plain.emit.mock.calls).toEqual([["agentEvent", { type: "status" }]]);
    expect(reader.emit.mock.calls).toEqual([
      ["agentEvent", { type: "status" }],
      ["agentEvent", { type: "text" }],
    ]);
    expect(quiet.emit).not.toHaveBeenCalled();

    frames.setAgentSubscription(plain.bridge, false);
    m.onAgent!(envelope("a1", "status"));
    await tick();
    expect(plain.emit).toHaveBeenCalledTimes(1);
  });

  it("sends agent events only of projects the extension is on in", async () => {
    m.agents = { a1: { info: { projectId: "p" } }, b1: { info: { projectId: "q" } } };
    m.scopes = { "e.scoped": new Set(["q"]) };
    const frame = fakeFrame("e.scoped", "panel", ["agents:read"]);
    add(frame);
    frames.setAgentSubscription(frame.bridge, true);
    m.onAgent!(envelope("a1", "status"));
    m.onAgent!(envelope("b1", "error"));
    await tick();
    expect(frame.emit.mock.calls).toEqual([["agentEvent", { type: "error" }]]);
  });

  it("sends project events to subscribers that see the project, and every-project ones to all", () => {
    m.scopes = { "e.scoped": new Set(["q"]) };
    const scoped = fakeFrame("e.scoped", "panel", ["agents:read"]);
    const quiet = fakeFrame("e.quiet", "panel", ["agents:read"]);
    [scoped, quiet].forEach(add);
    frames.setAgentSubscription(scoped.bridge, true);
    m.onEngine!({ type: "memoryChanged", projectId: "p" } as EngineEvent);
    m.onEngine!({ type: "memoryChanged", projectId: "q" } as EngineEvent);
    m.onEngine!({ type: "skillsChanged" } as EngineEvent);
    m.onEngine!({ type: "extensionsChanged", generation: 3 } as EngineEvent);
    expect(scoped.emit.mock.calls).toEqual([
      ["agentEvent", { type: "memoryChanged", projectId: "q" }],
      ["agentEvent", { type: "skillsChanged", projectId: null }],
    ]);
    expect(quiet.emit).not.toHaveBeenCalled();
  });

  it("asks again which projects extensions are on in when extensions or projects change", () => {
    m.onEngine!({ type: "extensionsChanged", generation: 2 } as EngineEvent);
    const projects: unknown[] = [];
    m.onProjects!({ projects }, { projects });
    expect(m.forgetScopes).toHaveBeenCalledTimes(1);
    m.onProjects!({ projects: [] }, { projects: [{}] });
    expect(m.forgetScopes).toHaveBeenCalledTimes(2);
  });

  it("stops sending agent events to a frame once it's removed", async () => {
    m.agents = { a1: { info: { projectId: "p" } } };
    const frame = fakeFrame("e.removed", "panel");
    const remove = add(frame);
    frames.setAgentSubscription(frame.bridge, true);
    remove();
    m.onAgent!(envelope("a1", "status"));
    await tick();
    expect(frame.emit).not.toHaveBeenCalled();
  });

  it("sends changed settings to frames that own them or may write any", () => {
    const owner = fakeFrame("s.owner", "panel", [], ["meter.budget"]);
    const writer = fakeFrame("s.writer", "panel", ["settings:write"]);
    const other = fakeFrame("s.other", "panel");
    [owner, writer, other].forEach(add);

    const before = { prefs: { values: { "meter.budget": 5, "ui.zoom": 1 } } };
    m.onPrefs!({ prefs: { values: { "meter.budget": 5, "ui.zoom": 2 } } }, before);
    m.onPrefs!({ prefs: { values: { "meter.budget": 6, "ui.zoom": 1 } } }, before);

    expect(owner.emit.mock.calls).toEqual([["settingChanged", { key: "meter.budget", value: 6 }]]);
    expect(writer.emit.mock.calls).toEqual([
      ["settingChanged", { key: "ui.zoom", value: 2 }],
      ["settingChanged", { key: "meter.budget", value: 6 }],
    ]);
    expect(other.emit).not.toHaveBeenCalled();
  });

  it("compares settings by value and ignores unchanged or missing values", () => {
    const writer = fakeFrame("s.cmp", "panel", ["settings:write"]);
    add(writer);
    const values = { list: [1, 2] };
    m.onPrefs!({ prefs: { values } }, { prefs: { values } });
    m.onPrefs!({ prefs: { values: { list: [1, 2] } } }, { prefs: { values } });
    m.onPrefs!({ prefs: null }, { prefs: { values } });
    expect(writer.emit).not.toHaveBeenCalled();
    // The first load sends everything.
    m.onPrefs!({ prefs: { values } }, { prefs: null });
    expect(writer.emit).toHaveBeenCalledWith("settingChanged", { key: "list", value: [1, 2] });
  });

  describe("hook calls", () => {
    const hookCall = (extensionId: string) =>
      ({ type: "extensionHookCall", callId: "c1", extensionId, registrationId: "hook-9", input: { hook_event_name: "Stop" } }) as unknown as EngineEvent;

    it("answers with what the main page's handler returned", async () => {
      const main = fakeFrame("k.main");
      main.call.mockResolvedValueOnce({ decision: "block" });
      add(main);
      m.onEngine!(hookCall("k.main"));
      await vi.waitFor(() => expect(api.extensionHookResult).toHaveBeenCalledWith("c1", { decision: "block" }));
      expect(main.call).toHaveBeenCalledWith("hook", { registrationId: "hook-9", input: { hook_event_name: "Stop" } }, 600_000);
    });

    it("proceeds when the handler returns nothing", async () => {
      add(fakeFrame("k.empty"));
      m.onEngine!(hookCall("k.empty"));
      await vi.waitFor(() => expect(api.extensionHookResult).toHaveBeenCalledWith("c1", {}));
    });

    it("answers null when the handler fails or there's no main page", async () => {
      const main = fakeFrame("k.fail");
      main.call.mockRejectedValueOnce(new Error("boom"));
      add(main);
      m.onEngine!(hookCall("k.fail"));
      m.onEngine!(hookCall("k.none"));
      await vi.waitFor(() => expect(api.extensionHookResult).toHaveBeenCalledTimes(2));
      expect(api.extensionHookResult.mock.calls).toEqual([
        ["c1", null],
        ["c1", null],
      ]);
    });

    it("swallows a refused late answer", async () => {
      api.extensionHookResult.mockRejectedValueOnce(new Error("timed out"));
      add(fakeFrame("k.late"));
      m.onEngine!(hookCall("k.late"));
      await vi.waitFor(() => expect(api.extensionHookResult).toHaveBeenCalled());
    });

    it("ignores other engine events", async () => {
      m.onEngine!({ type: "extensionsChanged" } as unknown as EngineEvent);
      await tick();
      expect(api.extensionHookResult).not.toHaveBeenCalled();
    });
  });

  it("stops everything it started", () => {
    stop();
    expect([m.onAgent, m.onEngine, m.onTheme, m.onPrefs]).toEqual([null, null, null, null]);
    stop = () => {};
  });
});
