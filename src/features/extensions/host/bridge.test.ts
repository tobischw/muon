import { describe, expect, it, vi } from "vitest";
import { HOST_LIMITS, HOST_METHOD_PERMISSIONS, type HostMethod } from "@/lib/extension-host-api";
import { FrameBridge, HostCallError, type FramePort } from "./bridge";
import { allowsUrl, checkCall, type FrameIdentity } from "./permissions";

function identity(overrides: Partial<FrameIdentity> = {}): FrameIdentity {
  return {
    extensionId: "acme.meter",
    version: "1.0.0",
    surface: "panel",
    granted: [],
    ownSettings: ["meter.budget"],
    ownPanels: ["spend"],
    ownStatusItems: ["cost"],
    ownThreadMarks: ["prOpen"],
    ...overrides,
  };
}

/** A fake frame window that records what the host posts to it. */
function fakeFrame() {
  const sent: Record<string, unknown>[] = [];
  const port: FramePort = { postMessage: (message) => sent.push(message as Record<string, unknown>) };
  return { port, sent };
}

function setup(overrides: Partial<FrameIdentity> = {}, now = () => 0) {
  const frame = fakeFrame();
  const handle = vi.fn(async (method: HostMethod) => `ran ${method}`);
  const bridge = new FrameBridge({ identity: identity(overrides), port: () => frame.port, handle, now });
  const call = async (method: string, params: unknown = {}, id = 1) => {
    bridge.receive({ source: frame.port, data: { muon: 1, id, method, params } });
    await vi.waitFor(() => expect(frame.sent.some((m) => m.id === id)).toBe(true));
    return frame.sent.find((m) => m.id === id)!;
  };
  return { bridge, frame, handle, call };
}

describe("FrameBridge", () => {
  it("ignores messages from anything but its own frame", async () => {
    const { bridge, frame, handle } = setup();
    bridge.receive({ source: {}, data: { muon: 1, id: 1, method: "ui.toast", params: { message: "hi" } } });
    bridge.receive({ source: null, data: { muon: 1, id: 2, method: "ui.toast", params: { message: "hi" } } });
    await Promise.resolve();
    expect(handle).not.toHaveBeenCalled();
    expect(frame.sent).toEqual([]);
  });

  it("ignores messages that aren't the protocol", async () => {
    const { bridge, frame, handle } = setup();
    for (const data of ["hello", null, { id: 1, method: "ui.toast" }, { muon: 2, id: 1, method: "ui.toast" }, { muon: 1, method: "x" }]) {
      bridge.receive({ source: frame.port, data });
    }
    await Promise.resolve();
    expect(handle).not.toHaveBeenCalled();
  });

  it("answers allowed calls with the host's result", async () => {
    const { call, handle } = setup();
    expect(await call("ui.toast", { message: "hi" })).toEqual({ muon: 1, id: 1, result: "ran ui.toast" });
    expect(handle).toHaveBeenCalledWith("ui.toast", { message: "hi" });
  });

  it("refuses ungranted calls before they reach the host", async () => {
    const { call, handle } = setup();
    const reply = await call("agents.list");
    expect(reply.error).toMatchObject({ code: "permission_denied" });
    expect(handle).not.toHaveBeenCalled();
  });

  it("refuses unknown methods", async () => {
    const { call, handle } = setup({ granted: ["agents:read"] });
    expect((await call("__proto__")).error).toMatchObject({ code: "not_found" });
    expect((await call("invoke", {}, 2)).error).toMatchObject({ code: "not_found" });
    expect(handle).not.toHaveBeenCalled();
  });

  it("caps the message size", async () => {
    const { call, handle } = setup();
    const reply = await call("storage.set", { key: "x", value: "a".repeat(HOST_LIMITS.maxMessageBytes) });
    expect(reply.error).toMatchObject({ code: "invalid" });
    expect(handle).not.toHaveBeenCalled();
  });

  it("rate-limits each frame", async () => {
    let time = 0;
    const { call } = setup({}, () => time);
    for (let id = 1; id <= HOST_LIMITS.callsPerSecond; id++) {
      expect((await call("ui.toast", { message: "x" }, id)).result).toBe("ran ui.toast");
    }
    expect((await call("ui.toast", { message: "x" }, 999)).error).toMatchObject({ code: "rate_limited" });
    time = 1000;
    expect((await call("ui.toast", { message: "x" }, 1000)).result).toBe("ran ui.toast");
  });

  it("maps errors: its own codes, the engine's permission errors, and the rest as internal", async () => {
    const frame = fakeFrame();
    const errors = [new HostCallError("not_found", "No such agent"), "Permission denied: acme.meter needs \"shell\"", new Error("boom")];
    const bridge = new FrameBridge({
      identity: identity(),
      port: () => frame.port,
      handle: async () => {
        throw errors.shift();
      },
    });
    for (const id of [1, 2, 3]) bridge.receive({ source: frame.port, data: { muon: 1, id, method: "ui.toast", params: {} } });
    await vi.waitFor(() => expect(frame.sent).toHaveLength(3));
    expect(frame.sent.map((m) => (m.error as { code: string }).code)).toEqual(["not_found", "permission_denied", "internal"]);
  });

  it("calls the frame and resolves with its reply", async () => {
    const { bridge, frame } = setup({ surface: "main" });
    const answer = bridge.call("command", { name: "refresh", args: null }, 1000);
    const sent = frame.sent[0];
    expect(sent).toMatchObject({ muon: 1, method: "command", params: { name: "refresh", args: null } });
    bridge.receive({ source: frame.port, data: { muon: 1, id: sent.id, result: { ok: true } } });
    await expect(answer).resolves.toEqual({ ok: true });
  });

  it("fails frame calls on error replies, timeouts and dispose", async () => {
    vi.useFakeTimers();
    try {
      const { bridge, frame } = setup({ surface: "main" });
      const failing = bridge.call("command", { name: "x", args: null }, 1000);
      bridge.receive({ source: frame.port, data: { muon: 1, id: frame.sent[0].id, error: { code: "internal", message: "nope" } } });
      await expect(failing).rejects.toThrow("nope");

      const slow = bridge.call("init", { extension: { id: "a.b", version: "1" }, context: { surface: "main" }, theme: { dark: false, tokens: {} } }, 1000);
      vi.advanceTimersByTime(1000);
      await expect(slow).rejects.toThrow("in time");

      const open = bridge.call("command", { name: "y", args: null }, 1000);
      bridge.dispose();
      await expect(open).rejects.toThrow("closed");
    } finally {
      vi.useRealTimers();
    }
  });

  it("doesn't let a frame answer a call it wasn't asked", async () => {
    const { bridge, frame } = setup();
    bridge.receive({ source: frame.port, data: { muon: 1, id: 42, result: "spoofed" } });
    expect(frame.sent).toEqual([]);
  });

  it("goes quiet once disposed", async () => {
    const { bridge, frame, handle } = setup();
    bridge.dispose();
    bridge.receive({ source: frame.port, data: { muon: 1, id: 1, method: "ui.toast", params: {} } });
    bridge.emit("theme", { dark: true, tokens: {} });
    await Promise.resolve();
    expect(handle).not.toHaveBeenCalled();
    expect(frame.sent).toEqual([]);
  });
});

describe("checkCall", () => {
  const plainParams: Partial<Record<HostMethod, Record<string, unknown>>> = {
    "net.fetch": { url: "https://api.acme.dev/x" },
    "hooks.on": { event: "PreToolUse", matcher: null },
    "ui.openPanel": { panelId: "spend" },
    "ui.setStatus": { itemId: "cost", text: "$1" },
    "ui.setThreadMark": { agentId: "t1", markId: "prOpen", on: true },
    "ui.setBadge": { panelId: "spend", count: 2 },
    "ui.openUrl": { url: "https://acme.dev" },
    "commands.execute": { commandId: "acme.meter.refresh" },
    "settings.get": { key: "meter.budget" },
    "settings.set": { key: "meter.budget", value: 5 },
  };

  // Every row of the permission table: refused without its permission, allowed with it.
  for (const [method, needed] of Object.entries(HOST_METHOD_PERMISSIONS) as [HostMethod, string | null][]) {
    it(`${method} needs ${needed ?? "nothing"}`, () => {
      const permission = needed === "network" ? "network:https://api.acme.dev" : needed === "hooks" ? "hooks:PreToolUse" : needed;
      const surface = method.startsWith("hooks.") || method.startsWith("commands.register") || method.startsWith("commands.unregister") || method === "ui.setTitle" ? (method === "ui.setTitle" ? "panel" : "main") : "panel";
      const params = plainParams[method] ?? {};
      if (permission) expect(checkCall(identity({ surface }), method, params)).toMatchObject({ code: "permission_denied" });
      expect(checkCall(identity({ surface, granted: permission ? [permission] : [] }), method, params)).toBeNull();
    });
  }

  it("allows network only to the exact granted origin", () => {
    const granted = ["network:https://api.acme.dev", "network:http://localhost:11434"];
    expect(allowsUrl(granted, "https://api.acme.dev/v1?q=1")).toBe(true);
    expect(allowsUrl(granted, "http://localhost:11434/api/tags")).toBe(true);
    for (const url of [
      "http://api.acme.dev/",
      "https://api.acme.dev:8443/",
      "https://api.acme.dev.evil.com/",
      "http://localhost:11435/",
      "file:///etc/passwd",
      "ipc://localhost/plugin%3Aopener%7Copen_url",
      "muon-ext://localhost/other.ext/1.0.0/x.json",
      "not a url",
    ]) {
      expect(allowsUrl(granted, url), url).toBe(false);
    }
    expect(allowsUrl(["network:*"], "https://anything.dev")).toBe(true);
    expect(allowsUrl(["network:*"], "file:///etc/passwd")).toBe(false);
  });

  it("checks hooks per event", () => {
    const main = identity({ surface: "main", granted: ["hooks:PreToolUse"] });
    expect(checkCall(main, "hooks.on", { event: "PreToolUse", matcher: "bash" })).toBeNull();
    expect(checkCall(main, "hooks.on", { event: "Stop", matcher: null })).toMatchObject({ code: "permission_denied" });
    expect(checkCall(identity({ surface: "main", granted: ["hooks:*"] }), "hooks.on", { event: "Stop" })).toBeNull();
  });

  it("keeps hooks and runtime commands to the background page", () => {
    for (const surface of ["panel", "preview"] as const) {
      const frame = identity({ surface, granted: ["hooks:*"] });
      expect(checkCall(frame, "hooks.on", { event: "Stop" })).toMatchObject({ code: "permission_denied" });
      expect(checkCall(frame, "commands.register", { id: "x", title: "X" })).toMatchObject({ code: "permission_denied" });
    }
    expect(checkCall(identity({ surface: "main" }), "commands.register", { id: "x", title: "X" })).toBeNull();
  });

  it("limits panels, status items, commands and settings to the extension's own", () => {
    const frame = identity();
    expect(checkCall(frame, "ui.openPanel", { panelId: "someone-elses" })).toMatchObject({ code: "permission_denied" });
    expect(checkCall(frame, "ui.setStatus", { itemId: "other", text: "x" })).toMatchObject({ code: "permission_denied" });
    expect(checkCall(frame, "commands.execute", { commandId: "other.ext.run" })).toMatchObject({ code: "permission_denied" });
    expect(checkCall(frame, "commands.execute", { commandId: "acme.meterx.run" })).toMatchObject({ code: "permission_denied" });
    expect(checkCall(frame, "commands.execute", { commandId: "muon.newThread" })).toBeNull();
    expect(checkCall(frame, "commands.execute", { commandId: "muon.showPanel:changes" })).toBeNull();
    expect(checkCall(frame, "commands.execute", { commandId: "muon.setPreference" })).toMatchObject({ code: "permission_denied" });
    expect(checkCall(frame, "settings.set", { key: "agent.defaultMode", value: "fullAuto" })).toMatchObject({ code: "permission_denied" });
    expect(checkCall(identity({ granted: ["settings:write"] }), "settings.set", { key: "agent.defaultMode", value: "x" })).toBeNull();
  });

  it("limits thread marks and badges to the extension's own", () => {
    const frame = identity();
    expect(checkCall(frame, "ui.setThreadMark", { agentId: "t1", markId: "someone-elses", on: true })).toMatchObject({ code: "permission_denied" });
    expect(checkCall(frame, "ui.setBadge", { panelId: "board", count: 1 })).toMatchObject({ code: "permission_denied" });
  });

  it("lets toast buttons run only what the extension may execute", () => {
    const toast = (actions: unknown, granted: string[] = []) => checkCall(identity({ granted }), "ui.toast", { message: "x", actions });
    expect(toast([{ label: "Open", command: "acme.meter.open" }, { label: "New", command: "muon.newThread" }])).toBeNull();
    expect(toast([{ label: "Go", command: "muon.setPreference" }])).toMatchObject({ code: "permission_denied" });
    expect(toast([{ label: "Go", command: "other.ext.run" }])).toMatchObject({ code: "permission_denied" });
    expect(toast([{ label: "Merge", command: "muon.mergeThread" }])).toMatchObject({ code: "permission_denied" });
    expect(toast([{ label: "Merge", command: "muon.mergeThread" }], ["agents:read"])).toBeNull();
    expect(toast([{ label: "a", command: "muon.newThread" }, { label: "b", command: "muon.newThread" }, { label: "c", command: "muon.newThread" }])).toMatchObject({
      code: "invalid",
    });
    expect(toast([{ command: "muon.newThread" }])).toMatchObject({ code: "invalid" });
  });

  it("opens the merge confirmation only for extensions that see agents", () => {
    expect(checkCall(identity(), "commands.execute", { commandId: "muon.mergeThread" })).toMatchObject({ code: "permission_denied" });
    expect(checkCall(identity({ granted: ["agents:read"] }), "commands.execute", { commandId: "muon.mergeThread" })).toBeNull();
  });

  it("never lets an extension switch an agent to Full auto", () => {
    const control = identity({ granted: ["agents:control"] });
    const configure = (options: unknown) => checkCall(control, "agents.configure", { agentId: "t1", options });
    expect(configure({ mode: "fullAuto" })).toMatchObject({ code: "permission_denied", message: expect.stringMatching(/Full auto/) });
    expect(configure({ mode: "autoEdit" })).toBeNull();
    expect(configure({ mode: "ask", model: "x" })).toBeNull();
    const start = (mode: string) => checkCall(identity({ granted: ["agents:write"] }), "agents.startThread", { projectId: "p", prompt: "go", mode });
    expect(start("fullAuto")).toMatchObject({ code: "permission_denied" });
    expect(start("autoEdit")).toBeNull();
  });

  it("opens only web URLs and titles only panels", () => {
    expect(checkCall(identity(), "ui.openUrl", { url: "file:///Applications/Calculator.app" })).toMatchObject({ code: "invalid" });
    expect(checkCall(identity(), "ui.openUrl", { url: "javascript:alert(1)" })).toMatchObject({ code: "invalid" });
    expect(checkCall(identity({ surface: "main" }), "ui.setTitle", { title: "x" })).toMatchObject({ code: "permission_denied" });
  });

  it("refuses params that aren't an object", () => {
    expect(checkCall(identity(), "ui.toast", "hi")).toMatchObject({ code: "invalid" });
    expect(checkCall(identity(), "ui.toast", [1])).toMatchObject({ code: "invalid" });
  });
});
