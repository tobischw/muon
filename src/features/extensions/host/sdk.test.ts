// @vitest-environment jsdom
// The SDK (src-tauri/extension-sdk/muon.js) is plain JavaScript authors load as is; these tests
// keep it in step with the host contract and run it against a fake Muon.
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { HOST_METHOD_PERMISSIONS } from "@/lib/extension-host-api";
import { readText } from "@/sdk/styles/read-file";

const SDK_PATH = "../../../../src-tauri/extension-sdk/muon.js";
const source = readText(SDK_PATH, import.meta.url);

describe("muon.js", () => {
  it("calls exactly the host methods the contract defines", () => {
    const called = new Set([...source.matchAll(/call\("([\w.]+)"/g)].map(([, method]) => method));
    expect([...called].sort()).toEqual(Object.keys(HOST_METHOD_PERMISSIONS).sort());
  });

  it("handles every host call and event", () => {
    for (const name of ["init", "command", "hook", "context", "theme", "agentEvent", "settingChanged"]) {
      expect(source, name).toMatch(new RegExp(`\\n  (async )?${name}\\(`));
    }
  });
});

describe("muon.js against a fake host", () => {
  const sent: Record<string, unknown>[] = [];
  const fakeHost = { postMessage: (message: Record<string, unknown>) => sent.push(message) };
  let sdk: { muon: Record<string, any>; MuonError: new (code: string, message: string) => Error };
  const originalParent = window.parent;

  /** A message from the host, as the frame would receive it. */
  function fromHost(data: unknown, source: unknown = fakeHost) {
    const event = new Event("message");
    Object.defineProperties(event, { data: { value: data }, source: { value: source } });
    window.dispatchEvent(event);
  }

  const lastSent = () => sent[sent.length - 1];
  const reply = async (result: unknown) => {
    const { id } = lastSent();
    fromHost({ muon: 1, id, result });
  };

  beforeAll(async () => {
    Object.defineProperty(window, "parent", { value: fakeHost, configurable: true });
    sdk = await import(/* @vite-ignore */ SDK_PATH);
  });
  afterAll(() => {
    Object.defineProperty(window, "parent", { value: originalParent, configurable: true });
  });

  it("answers init, then applies the theme and context", async () => {
    fromHost({
      muon: 1,
      id: 1,
      method: "init",
      params: { extension: { id: "acme.meter", version: "1.0.0" }, context: { surface: "main" }, theme: { dark: true, tokens: { background: "#121212" } } },
    });
    await sdk.muon.ready;
    expect(lastSent()).toEqual({ muon: 1, id: 1, result: null });
    expect(sdk.muon.extension).toEqual({ id: "acme.meter", version: "1.0.0" });
    expect(document.documentElement.classList.contains("dark")).toBe(true);
    expect(document.documentElement.style.getPropertyValue("--background")).toBe("#121212");

    fromHost({ muon: 1, event: "theme", data: { dark: false, tokens: { background: "#fff" } } });
    expect(document.documentElement.classList.contains("dark")).toBe(false);
  });

  it("ignores messages that don't come from Muon", async () => {
    const before = sent.length;
    fromHost({ muon: 1, id: 9, method: "init", params: {} }, window);
    fromHost({ muon: 1, event: "context", data: { surface: "panel", panelId: "x" } }, {});
    expect(sent.length).toBe(before);
    expect(sdk.muon.context).toEqual({ surface: "main" });
  });

  it("sends calls and resolves with the reply", async () => {
    const list = sdk.muon.agents.list({ projectId: "p1" });
    expect(lastSent()).toMatchObject({ muon: 1, method: "agents.list", params: { projectId: "p1" } });
    await reply([{ id: "t1" }]);
    await expect(list).resolves.toEqual([{ id: "t1" }]);
  });

  it("rejects with a MuonError carrying the code", async () => {
    const shell = sdk.muon.shell.run("t1", "ls");
    const { id } = lastSent();
    fromHost({ muon: 1, id, error: { code: "permission_denied", message: 'Needs "shell"' } });
    await expect(shell).rejects.toMatchObject({ name: "MuonError", code: "permission_denied" });
  });

  it("runs command handlers and reports their failures", async () => {
    sdk.muon.onCommand("refresh", (args: unknown) => ({ got: args }));
    fromHost({ muon: 1, id: 2, method: "command", params: { name: "refresh", args: 5 } });
    await new Promise((r) => setTimeout(r, 0));
    expect(lastSent()).toEqual({ muon: 1, id: 2, result: { got: 5 } });

    fromHost({ muon: 1, id: 3, method: "command", params: { name: "missing", args: null } });
    await new Promise((r) => setTimeout(r, 0));
    expect(lastSent()).toMatchObject({ muon: 1, id: 3, error: { code: "not_found" } });
  });

  it("registers runtime commands and runs them by id", async () => {
    const unregister = sdk.muon.commands.register({ id: "pause", title: "Pause agents" }, () => "paused");
    expect(lastSent()).toMatchObject({ method: "commands.register", params: { id: "pause", title: "Pause agents" } });
    await reply(null);
    fromHost({ muon: 1, id: 4, method: "command", params: { name: "pause", args: null } });
    await new Promise((r) => setTimeout(r, 0));
    expect(lastSent()).toEqual({ muon: 1, id: 4, result: "paused" });
    unregister();
    expect(lastSent()).toMatchObject({ method: "commands.unregister", params: { id: "pause" } });
  });

  it("registers hooks and answers hook calls", async () => {
    const on = sdk.muon.hooks.on("PreToolUse", "bash", (input: { tool_name: string }) =>
      input.tool_name === "bash" ? { decision: "deny", reason: "no shell" } : undefined,
    );
    expect(lastSent()).toMatchObject({ method: "hooks.on", params: { event: "PreToolUse", matcher: "bash" } });
    await reply({ registrationId: "hook-1" });
    const off = await on;
    fromHost({ muon: 1, id: 5, method: "hook", params: { registrationId: "hook-1", input: { tool_name: "bash" } } });
    await new Promise((r) => setTimeout(r, 0));
    expect(lastSent()).toEqual({ muon: 1, id: 5, result: { decision: "deny", reason: "no shell" } });
    void off();
    expect(lastSent()).toMatchObject({ method: "hooks.off", params: { registrationId: "hook-1" } });
  });

  it("subscribes to agent events while someone listens", async () => {
    const seen: unknown[] = [];
    const stop = sdk.muon.agents.onEvent((e: unknown) => seen.push(e));
    expect(lastSent()).toMatchObject({ method: "agents.subscribe" });
    await reply(null);
    fromHost({ muon: 1, event: "agentEvent", data: { type: "status", agent: { id: "t1" } } });
    expect(seen).toEqual([{ type: "status", agent: { id: "t1" } }]);
    stop();
    expect(lastSent()).toMatchObject({ method: "agents.unsubscribe" });
  });
});
