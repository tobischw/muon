// Edge cases of the per-call rules; bridge.test.ts walks the permission table itself.
import { describe, expect, it } from "vitest";
import { allowsUrl, checkCall, isHostMethod, openUrlNeedsConsent, webOrigin, type FrameIdentity } from "./permissions";

function frame(overrides: Partial<FrameIdentity> = {}): FrameIdentity {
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

describe("isHostMethod", () => {
  it("knows only the table's own keys, not inherited object properties", () => {
    expect(isHostMethod("agents.list")).toBe(true);
    for (const name of ["toString", "constructor", "hasOwnProperty", "__proto__", "", "agents"]) {
      expect(isHostMethod(name), name).toBe(false);
    }
  });
});

describe("openUrlNeedsConsent", () => {
  it("opens directly only where the extension may already fetch", () => {
    expect(openUrlNeedsConsent([], "https://acme.dev/docs")).toBe(true);
    expect(openUrlNeedsConsent(["network:https://acme.dev"], "https://acme.dev/docs?x=1")).toBe(false);
    expect(openUrlNeedsConsent(["network:https://acme.dev"], "https://evil.dev/?d=secret")).toBe(true);
    expect(openUrlNeedsConsent(["network:*"], "https://evil.dev/")).toBe(false);
  });
});

describe("webOrigin", () => {
  it("normalizes http(s) URLs to their origin", () => {
    expect(webOrigin("https://API.Acme.dev:443/v1?q=1#x")).toBe("https://api.acme.dev");
    expect(webOrigin("http://localhost:8080/path")).toBe("http://localhost:8080");
    expect(webOrigin("https://user:secret@acme.dev/")).toBe("https://acme.dev");
  });

  it("is null for other schemes and for text that isn't a URL", () => {
    for (const url of ["ftp://acme.dev", "data:text/plain,hi", "javascript:alert(1)", "//acme.dev", "acme.dev", ""]) {
      expect(webOrigin(url), url).toBeNull();
    }
  });
});

describe("allowsUrl", () => {
  it("matches a granted origin however it was written", () => {
    expect(allowsUrl(["network:https://api.acme.dev:443/some/path"], "https://api.acme.dev/v1")).toBe(true);
    expect(allowsUrl(["network:HTTPS://API.ACME.DEV"], "https://api.acme.dev/v1")).toBe(true);
  });

  it("ignores grants that aren't network origins", () => {
    expect(allowsUrl(["network:api.acme.dev"], "https://api.acme.dev/")).toBe(false);
    expect(allowsUrl(["network:"], "https://api.acme.dev/")).toBe(false);
    expect(allowsUrl(["agents:read", "https://api.acme.dev"], "https://api.acme.dev/")).toBe(false);
    expect(allowsUrl([], "https://api.acme.dev/")).toBe(false);
  });
});

describe("checkCall", () => {
  it("treats missing params as empty and null params as invalid", () => {
    expect(checkCall(frame(), "storage.keys", undefined)).toBeNull();
    expect(checkCall(frame(), "storage.keys", null)).toMatchObject({ code: "invalid" });
    expect(checkCall(frame(), "storage.keys", 42)).toMatchObject({ code: "invalid" });
  });

  it("names an unknown method in its error", () => {
    expect(checkCall(frame(), "agents.delete", {})).toEqual({ code: "not_found", message: `There's no method "agents.delete"` });
  });

  it("refuses background-only methods elsewhere before looking at permissions", () => {
    const error = checkCall(frame({ surface: "preview" }), "hooks.on", {});
    expect(error).toMatchObject({ code: "permission_denied" });
    expect(error?.message).toMatch(/background page/);
  });

  it("calls a fetch without an http(s) URL invalid, not denied, even with network:*", () => {
    const anyHost = frame({ granted: ["network:*"] });
    expect(checkCall(anyHost, "net.fetch", {})).toMatchObject({ code: "invalid" });
    expect(checkCall(anyHost, "net.fetch", { url: 42 })).toMatchObject({ code: "invalid" });
    expect(checkCall(anyHost, "net.fetch", { url: "file:///etc/passwd" })).toMatchObject({ code: "invalid" });
    expect(checkCall(anyHost, "net.fetch", { url: "https://x.dev" })).toBeNull();
  });

  it("names the refused origin, not the full URL", () => {
    const error = checkCall(frame({ granted: ["network:https://api.acme.dev"] }), "net.fetch", { url: "https://evil.dev/steal?token=1" });
    expect(error).toEqual({ code: "permission_denied", message: "Not allowed to connect to https://evil.dev" });
  });

  it("needs an event to register a hook", () => {
    const main = frame({ surface: "main", granted: ["hooks:*"] });
    expect(checkCall(main, "hooks.on", {})).toMatchObject({ code: "invalid" });
    expect(checkCall(main, "hooks.on", { event: 1 })).toMatchObject({ code: "invalid" });
  });

  it("refuses scoped calls whose target is missing or not a string", () => {
    expect(checkCall(frame(), "ui.openPanel", {})).toMatchObject({ code: "permission_denied" });
    expect(checkCall(frame(), "ui.openPanel", { panelId: ["spend"] })).toMatchObject({ code: "permission_denied" });
    expect(checkCall(frame(), "ui.setStatus", {})).toMatchObject({ code: "permission_denied" });
    expect(checkCall(frame(), "commands.execute", {})).toMatchObject({ code: "permission_denied" });
    expect(checkCall(frame(), "settings.get", {})).toMatchObject({ code: "permission_denied" });
    expect(checkCall(frame(), "ui.openUrl", {})).toMatchObject({ code: "invalid" });
  });

  it("lets settings:write read and write any setting key", () => {
    const writer = frame({ granted: ["settings:write"] });
    expect(checkCall(writer, "settings.get", { key: "agent.defaultMode" })).toBeNull();
    expect(checkCall(frame(), "settings.get", { key: "agent.defaultMode" })).toMatchObject({ code: "permission_denied" });
    expect(checkCall(frame(), "settings.get", { key: "meter.budget" })).toBeNull();
  });

  it("lets only extensions that may run a shell ask to make a branch", () => {
    const command = { commandId: "muon.createBranch" };
    expect(checkCall(frame({ granted: ["shell"] }), "commands.execute", command)).toBeNull();
    expect(checkCall(frame(), "commands.execute", command)).toMatchObject({ code: "permission_denied" });
  });

  it("lets every surface show any standalone panel through its command", () => {
    for (const surface of ["panel", "preview", "main"] as const) {
      expect(checkCall(frame({ surface }), "commands.execute", { commandId: "muon.showPanel:threads" })).toBeNull();
    }
  });
});
